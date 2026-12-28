#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Guide tests 1, 2, 3, 14 for hardware probing (sub-phase 2.2), driven
//! through the injectable command runner — no real GPUs or OS tools needed.

use std::time::{Duration, Instant};

use session::ollama::hardware::{detect_hardware_with, parse::parse_nvidia_smi, InferenceDevice};

/// Runner returning canned stdout keyed by argv[0] (None = command absent).
fn fake_runner(
    entries: &'static [(&'static str, Option<&'static str>)],
) -> impl Fn(&[&str]) -> Option<String> + Sync {
    move |argv: &[&str]| {
        entries
            .iter()
            .find(|(program, _)| *program == argv[0])
            .and_then(|(_, out)| *out)
            .map(str::to_string)
    }
}

// Guide test 1: two 8GB NVIDIA GPUs -> summed 16384 MB, count 2, NvidiaGpu.
#[test]
fn nvidia_two_gpus_summed() {
    let runner = fake_runner(&[(
        "nvidia-smi",
        Some("NVIDIA GeForce RTX 4070, 8192, 7000, 1192\nNVIDIA GeForce RTX 4070, 8192, 7100, 1092\n"),
    )]);
    let profile = detect_hardware_with(&runner, Some(32_768));
    assert_eq!(profile.nvidia_vram_mb, Some(16_384));
    assert_eq!(profile.primary_inference_device, InferenceDevice::NvidiaGpu);
    assert_eq!(profile.gpu_count, 2);
    assert_eq!(profile.primary_inference_vram_mb, 16_384);
    let info = parse_nvidia_smi("NVIDIA GeForce RTX 4070, 8192, 7000, 1192\n").unwrap();
    assert_eq!(info.first_name.as_deref(), Some("NVIDIA GeForce RTX 4070"));
}

// Guide test 2: Apple M3 + 32GB unified memory -> 28672 effective, lookup
// value 37273 (x1.3) selects the 20000 MB tier-table row.
#[test]
fn apple_silicon_unified_memory() {
    let runner = fake_runner(&[
        (
            "system_profiler",
            Some("{\"SPHardwareDataType\":[{\"chip_type\":\"Apple M3 Pro\",\"machine_model\":\"MacBookPro18,3\"}]}"),
        ),
        ("sysctl", Some("34359738368\n")),
    ]);
    // RAM not pre-probed: merge must take sysctl's 32768 as system RAM.
    let profile = detect_hardware_with(&runner, None);
    assert_eq!(profile.apple_silicon_memory_mb, Some(28_672));
    assert_eq!(profile.system_ram_mb, 32_768);
    assert_eq!(
        profile.primary_inference_device,
        InferenceDevice::AppleSilicon
    );
    let primary = profile.primary_inference_vram_mb;
    assert!((37270..=37276).contains(&primary), "primary={primary}");
    let row = session::ollama::tiers::table::row_for_vram(primary);
    assert_eq!(row.min_vram_mb, 20_000);
}

// Guide test 3: no GPU probes answer, 32GB RAM -> Cpu, budget 14336.
#[test]
fn cpu_only_budget() {
    let runner = fake_runner(&[]);
    let profile = detect_hardware_with(&runner, Some(32_768));
    assert_eq!(profile.primary_inference_device, InferenceDevice::Cpu);
    assert_eq!(profile.cpu_inference_budget_mb, 14_336);
    assert_eq!(profile.primary_inference_vram_mb, 14_336);
    assert_eq!(profile.gpu_count, 0);
}

// Guide test 14: probes sleeping 300ms each still finish <600ms total
// (parallel threads; guide nominal bound 500ms, debug margin applied).
#[test]
fn probes_run_in_parallel() {
    let runner = |_argv: &[&str]| {
        std::thread::sleep(Duration::from_millis(300));
        None
    };
    let started = Instant::now();
    let profile = detect_hardware_with(&runner, Some(16_384));
    let elapsed = started.elapsed();
    eprintln!("guide test 14: parallel detection took {elapsed:?}");
    assert_eq!(profile.primary_inference_device, InferenceDevice::Cpu);
    assert!(
        elapsed < Duration::from_millis(600),
        "detection took {elapsed:?} (sequential would be ~900ms+)"
    );
}
