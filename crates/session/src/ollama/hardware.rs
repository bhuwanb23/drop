//! Best-effort hardware probing (sub-phase 2.2): detects available VRAM /
//! unified memory / system RAM so tier assignment can match models to what
//! the machine can actually run.
//!
//! The guide specifies `tokio::join!` parallelism; per the 2.2 plan review
//! the probes instead run on `std::thread::scope` worker threads (2.1 went
//! deliberately blocking). Each probe is a subprocess call through an
//! injectable [`CommandRunner`] with a hard 5s timeout; the slowest probe
//! bounds total detection time. Any probe failure degrades to `None` —
//! probing must never block or break session startup.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub mod parse;

/// Per-probe subprocess timeout (guide: abort a hung probe at 5s).
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// OS/kernel reservation subtracted from RAM for inference budgets (MiB).
const OS_RESERVE_MB: u64 = 4096;
/// Assumed system RAM when every RAM probe fails (MiB).
const DEFAULT_RAM_MB: u64 = 16_384;
/// Apple Silicon tier-lookup multiplier (unified memory efficiency).
const APPLE_LOOKUP_MULTIPLIER: f64 = 1.3;
/// AMD effective-VRAM discount for ROCm overhead.
const AMD_EFFECTIVE_FRACTION: f64 = 0.8;

const NVIDIA_SMI_ARGS: &[&str] = &[
    "nvidia-smi",
    "--query-gpu=name,memory.total,memory.free,memory.used",
    "--format=csv,noheader,nounits",
];
const SYSTEM_PROFILER_ARGS: &[&str] = &["system_profiler", "SPHardwareDataType", "-json"];
const SYSCTL_MEMSIZE_ARGS: &[&str] = &["sysctl", "-n", "hw.memsize"];
const ROCM_SMI_ARGS: &[&str] = &["rocm-smi", "--showmeminfo", "vram", "--csv"];

/// Inference device that will run the models, by detection priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InferenceDevice {
    NvidiaGpu,
    AppleSilicon,
    AmdGpu,
    Cpu,
}

impl InferenceDevice {
    /// Human-readable device label for reports and log lines.
    pub fn label(&self) -> &'static str {
        match self {
            Self::NvidiaGpu => "NVIDIA GPU",
            Self::AppleSilicon => "Apple Silicon",
            Self::AmdGpu => "AMD GPU",
            Self::Cpu => "CPU",
        }
    }
}

/// How much to trust the hardware assessment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetectionConfidence {
    /// A GPU/unified-memory probe succeeded.
    High,
    /// Only system RAM was detected (CPU inference assumed).
    Medium,
    /// All probes failed; conservative defaults are in use.
    Low,
}

impl DetectionConfidence {
    pub fn label(&self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Medium => "Medium",
            Self::Low => "Low",
        }
    }
}

/// Consolidated hardware assessment consumed by tier assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareProfile {
    /// Total NVIDIA VRAM (MiB) summed across GPUs.
    pub nvidia_vram_mb: Option<u64>,
    /// Effective Apple Silicon unified memory (MiB): RAM − 4GB OS reserve.
    pub apple_silicon_memory_mb: Option<u64>,
    /// Effective AMD VRAM (MiB) after the 20% ROCm-overhead discount.
    pub amd_vram_mb: Option<u64>,
    /// Total system RAM (MiB); always populated (16GB default when unknown).
    pub system_ram_mb: u64,
    /// RAM available for CPU inference: 50% of (RAM − 4GB).
    pub cpu_inference_budget_mb: u64,
    /// Highest-priority detected inference device.
    pub primary_inference_device: InferenceDevice,
    /// Effective VRAM/memory for the primary device (tier-table lookup key;
    /// Apple Silicon stores the ×1.3 lookup value, CPU stores the budget).
    pub primary_inference_vram_mb: u64,
    /// Discrete GPUs detected (NVIDIA + AMD; unified memory counts 0).
    pub gpu_count: u32,
    /// Primary GPU model name when a probe reported one (display only).
    pub primary_gpu_name: Option<String>,
    pub detection_confidence: DetectionConfidence,
    pub detection_warnings: Vec<String>,
}

impl HardwareProfile {
    /// Synthetic profile for tests and host-injected scenarios: consistent
    /// fields for the given device, High confidence (Medium for CPU).
    pub fn synthetic(
        device: InferenceDevice,
        primary_inference_vram_mb: u64,
        system_ram_mb: u64,
    ) -> Self {
        let cpu_inference_budget_mb = cpu_budget_mb(system_ram_mb);
        let (nvidia, apple, amd, gpu_count, confidence) = match device {
            InferenceDevice::NvidiaGpu => (
                Some(primary_inference_vram_mb),
                None,
                None,
                1,
                DetectionConfidence::High,
            ),
            InferenceDevice::AppleSilicon => (
                None,
                Some(primary_inference_vram_mb),
                None,
                0,
                DetectionConfidence::High,
            ),
            InferenceDevice::AmdGpu => (
                None,
                None,
                Some(primary_inference_vram_mb),
                1,
                DetectionConfidence::High,
            ),
            InferenceDevice::Cpu => (None, None, None, 0, DetectionConfidence::Medium),
        };
        Self {
            nvidia_vram_mb: nvidia,
            apple_silicon_memory_mb: apple,
            amd_vram_mb: amd,
            system_ram_mb,
            cpu_inference_budget_mb,
            primary_inference_device: device,
            primary_inference_vram_mb,
            gpu_count,
            primary_gpu_name: None,
            detection_confidence: confidence,
            detection_warnings: Vec::new(),
        }
    }
}

/// CPU inference budget: half of RAM above the OS reserve.
pub fn cpu_budget_mb(system_ram_mb: u64) -> u64 {
    system_ram_mb.saturating_sub(OS_RESERVE_MB) / 2
}

/// Runs a probe command and returns its stdout on clean exit within the
/// timeout; `None` on spawn failure (ENOENT), nonzero exit, timeout, or
/// output that is not valid UTF-8. Output is read after exit — probe
/// outputs are far below the OS pipe buffer, so this cannot deadlock.
pub fn run_command_timeout(argv: &[&str], timeout: Duration) -> Option<String> {
    let mut child = Command::new(argv.first()?)
        .args(&argv[1..])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let mut out = String::new();
                child.stdout.take()?.read_to_string(&mut out).ok()?;
                return Some(out);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
}

/// Injectable probe runner: maps an argv to captured stdout.
pub type CommandRunner<'a> = &'a (dyn Fn(&[&str]) -> Option<String> + Sync);

/// Detect hardware with the production subprocess runner.
pub fn detect_hardware() -> HardwareProfile {
    let runner = |argv: &[&str]| run_command_timeout(argv, PROBE_TIMEOUT);
    let ram_mb = system_ram_mb_with(&runner);
    detect_hardware_with(&runner, ram_mb)
}

/// Detect hardware with an injected runner and pre-probed RAM (MiB).
/// The four probes run in parallel threads; the slowest bounds the total.
pub fn detect_hardware_with(runner: CommandRunner<'_>, ram_mb: Option<u64>) -> HardwareProfile {
    let (nvidia, apple_ram_mb, amd_total_mb) = std::thread::scope(|scope| {
        let nvidia_handle =
            scope.spawn(|| runner(NVIDIA_SMI_ARGS).and_then(|out| parse::parse_nvidia_smi(&out)));
        let apple_handle = scope.spawn(|| {
            let is_apple = runner(SYSTEM_PROFILER_ARGS)
                .map(|out| parse::parse_system_profiler_apple(&out))
                .unwrap_or(false);
            if !is_apple {
                return None;
            }
            runner(SYSCTL_MEMSIZE_ARGS).and_then(|out| parse::parse_memsize_bytes(&out))
        });
        let amd_handle =
            scope.spawn(|| runner(ROCM_SMI_ARGS).and_then(|out| parse::parse_rocm_smi(&out)));
        (
            nvidia_handle.join().ok().flatten(),
            apple_handle.join().ok().flatten(),
            amd_handle.join().ok().flatten(),
        )
    });

    let mut warnings: Vec<String> = Vec::new();
    let system_ram_mb = match ram_mb.or(apple_ram_mb) {
        Some(ram) => ram,
        None => {
            warnings.push(format!(
                "could not detect system RAM; assuming {DEFAULT_RAM_MB} MB"
            ));
            DEFAULT_RAM_MB
        }
    };
    let apple_silicon_memory_mb = apple_ram_mb.map(|ram| ram.saturating_sub(OS_RESERVE_MB));
    let amd_vram_mb = amd_total_mb.map(|total| (total as f64 * AMD_EFFECTIVE_FRACTION) as u64);
    let cpu_inference_budget_mb = cpu_budget_mb(system_ram_mb);

    let gpu_detected =
        nvidia.is_some() || apple_silicon_memory_mb.is_some() || amd_vram_mb.is_some();
    let detection_confidence = if gpu_detected {
        DetectionConfidence::High
    } else if ram_mb.is_some() || apple_ram_mb.is_some() {
        DetectionConfidence::Medium
    } else {
        DetectionConfidence::Low
    };

    let (device, primary_vram, gpu_name) = if let Some(info) = &nvidia {
        (
            InferenceDevice::NvidiaGpu,
            info.total_mb,
            info.first_name.clone(),
        )
    } else if let Some(effective) = apple_silicon_memory_mb {
        (
            InferenceDevice::AppleSilicon,
            (effective as f64 * APPLE_LOOKUP_MULTIPLIER) as u64,
            None,
        )
    } else if let Some(effective) = amd_vram_mb {
        (InferenceDevice::AmdGpu, effective, None)
    } else {
        (InferenceDevice::Cpu, cpu_inference_budget_mb, None)
    };

    HardwareProfile {
        nvidia_vram_mb: nvidia.as_ref().map(|info| info.total_mb),
        apple_silicon_memory_mb,
        amd_vram_mb,
        system_ram_mb,
        cpu_inference_budget_mb,
        primary_inference_device: device,
        primary_inference_vram_mb: primary_vram,
        gpu_count: nvidia.as_ref().map_or(0, |info| info.count) + u32::from(amd_total_mb.is_some()),
        primary_gpu_name: gpu_name,
        detection_confidence,
        detection_warnings: warnings,
    }
}

/// Platform system-RAM probe (MiB): FFI on Windows, `free -b` on Linux,
/// `sysctl hw.memsize` on macOS.
fn system_ram_mb_with(runner: CommandRunner<'_>) -> Option<u64> {
    platform_ram_mb(runner)
}

#[cfg(windows)]
fn platform_ram_mb(runner: CommandRunner<'_>) -> Option<u64> {
    let _ = runner;
    windows_total_ram_mb()
}

#[cfg(target_os = "linux")]
fn platform_ram_mb(runner: CommandRunner<'_>) -> Option<u64> {
    runner(&["free", "-b"]).and_then(|out| parse::parse_free_b(&out))
}

#[cfg(target_os = "macos")]
fn platform_ram_mb(runner: CommandRunner<'_>) -> Option<u64> {
    runner(SYSCTL_MEMSIZE_ARGS).and_then(|out| parse::parse_memsize_bytes(&out))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn platform_ram_mb(runner: CommandRunner<'_>) -> Option<u64> {
    let _ = runner;
    None
}

#[cfg(windows)]
fn windows_total_ram_mb() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }
    // SAFETY: buffer is a fully-initialized struct whose size is reported in
    // dw_length before the call, per the Win32 contract.
    let mut status = MemoryStatusEx {
        dw_length: u32::try_from(std::mem::size_of::<MemoryStatusEx>()).ok()?,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 || status.ull_total_phys == 0 {
        return None;
    }
    Some(status.ull_total_phys / (1024 * 1024))
}
