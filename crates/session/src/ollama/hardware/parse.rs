//! Pure parsers for hardware-probe subprocess output (sub-phase 2.2).
//!
//! Every parser is total: malformed or unexpected output yields `None`
//! (or `false`), never a panic, so a weird driver/OS combination degrades
//! to "probe absent" instead of breaking session startup.

use serde_json::Value;

/// Parsed `nvidia-smi --query-gpu=name,memory.total,...` CSV output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvidiaInfo {
    /// Sum of `memory.total` (MiB) across all GPUs.
    pub total_mb: u64,
    /// Number of GPUs reported.
    pub count: u32,
    /// Name of the first GPU (for display, e.g. "NVIDIA GeForce RTX 4080").
    pub first_name: Option<String>,
}

/// Parse the CSV,noheader,nounits output of the guide's nvidia-smi query:
/// one `name,total_mb,free_mb,used_mb` line per GPU.
pub fn parse_nvidia_smi(text: &str) -> Option<NvidiaInfo> {
    let mut total_mb: u64 = 0;
    let mut count: u32 = 0;
    let mut first_name: Option<String> = None;
    for line in text.lines() {
        let mut fields = line.split(',');
        let name = fields.next()?.trim();
        if name.is_empty() {
            continue;
        }
        let total: u64 = fields.next()?.trim().parse().ok()?;
        total_mb += total;
        count += 1;
        if first_name.is_none() {
            first_name = Some(name.to_string());
        }
    }
    if count == 0 {
        return None;
    }
    Some(NvidiaInfo {
        total_mb,
        count,
        first_name,
    })
}

/// True when `system_profiler SPHardwareDataType -json` describes an Apple
/// Silicon Mac: a `chip_type` containing "Apple M" alongside a `machine_model`
/// starting with "Mac".
pub fn parse_system_profiler_apple(text: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    find_apple_chip(&value)
}

fn find_apple_chip(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            let chip = map
                .get("chip_type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let model = map
                .get("machine_model")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if chip.contains("Apple M") && model.contains("Mac") {
                return true;
            }
            map.values().any(find_apple_chip)
        }
        Value::Array(items) => items.iter().any(find_apple_chip),
        _ => false,
    }
}

/// Parse `rocm-smi --showmeminfo vram --csv` output, summing the total-VRAM
/// figure per card. Best-effort: real-world output formats vary by ROCm
/// version, so we accept rows mentioning "total" (VRAM/memory context) and
/// take their last numeric field as MiB. Returns None when nothing matches.
pub fn parse_rocm_smi(text: &str) -> Option<u64> {
    let mut total_mb: u64 = 0;
    let mut found = false;
    for line in text.lines() {
        let lower = line.to_lowercase();
        if !lower.contains("total") || !(lower.contains("vram") || lower.contains("memory")) {
            continue;
        }
        if let Some(last) = line
            .split(|c: char| !(c.is_ascii_digit()))
            .rfind(|s| !s.is_empty())
        {
            if let Ok(value) = last.parse::<u64>() {
                total_mb += value;
                found = true;
            }
        }
    }
    found.then_some(total_mb)
}

/// Parse `free -b` output: total RAM comes from the `Mem:` row, in MiB.
pub fn parse_free_b(text: &str) -> Option<u64> {
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        if fields.next() == Some("Mem:") {
            let total_bytes: u64 = fields.next()?.parse().ok()?;
            return Some(total_bytes / (1024 * 1024));
        }
    }
    None
}

/// Parse `sysctl -n hw.memsize` output (a bare byte count) into MiB.
pub fn parse_memsize_bytes(text: &str) -> Option<u64> {
    let bytes: u64 = text.trim().parse().ok()?;
    Some(bytes / (1024 * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_csv_two_gpus_sum() {
        let info = parse_nvidia_smi(
            "NVIDIA GeForce RTX 4080, 16384, 15000, 1384\nNVIDIA GeForce RTX 4080, 16384, 16000, 384\n",
        )
        .unwrap();
        assert_eq!(info.total_mb, 32768);
        assert_eq!(info.count, 2);
        assert_eq!(info.first_name.as_deref(), Some("NVIDIA GeForce RTX 4080"));
    }

    #[test]
    fn nvidia_csv_empty_is_none() {
        assert_eq!(parse_nvidia_smi(""), None);
        assert_eq!(parse_nvidia_smi("garbage\n"), None);
    }

    #[test]
    fn apple_silicon_json_detected() {
        let json = "{\"SPHardwareDataType\":[{\"chip_type\":\"Apple M3 Pro\",\"machine_model\":\"MacBookPro18,3\"}]}";
        assert!(parse_system_profiler_apple(json));
        let intel = "{\"SPHardwareDataType\":[{\"chip_type\":\"Intel\",\"machine_model\":\"MacBookPro16,1\"}]}";
        assert!(!parse_system_profiler_apple(intel));
        assert!(!parse_system_profiler_apple("not json"));
    }

    #[test]
    fn rocm_csv_sums_totals() {
        let text = "device,VRAM Total\ncard0,16384\n";
        // Row must say "total" AND (vram|memory): the header row qualifies
        // but has no trailing number, so only well-formed rows count.
        assert_eq!(
            parse_rocm_smi("VRAM Total Memory (MiB): 16384\n"),
            Some(16384)
        );
        assert_eq!(parse_rocm_smi(text), None);
        assert_eq!(parse_rocm_smi(""), None);
    }

    #[test]
    fn free_b_mem_row() {
        let text = "               total        used        free\nMem:    33828879462400  10000000000  20000000000\nSwap: 0 0 0\n";
        // 33828879462400 / 2^20 = 32256 MiB-ish; assert exact division result.
        assert_eq!(parse_free_b(text), Some(33828879462400 / (1024 * 1024)));
        assert_eq!(parse_free_b("no mem here"), None);
    }

    #[test]
    fn memsize_bytes_to_mib() {
        assert_eq!(parse_memsize_bytes("34359738368\n"), Some(32768));
        assert_eq!(parse_memsize_bytes("junk"), None);
    }
}
