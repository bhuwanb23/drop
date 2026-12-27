use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VerificationConfig {
    pub run_full_suite_on_complete: bool,
    pub mutation_sanity_check: bool,
    pub mutation_timeout_seconds: u64,
    pub holdout_fraction: f32,
    pub flaky_rerun_count: u32,
    pub stress_test_duration_seconds: u64,
    pub stress_test_multiplier: u32,
}

impl Default for VerificationConfig {
    fn default() -> Self {
        Self {
            run_full_suite_on_complete: true,
            mutation_sanity_check: true,
            mutation_timeout_seconds: 30,
            holdout_fraction: 0.25,
            flaky_rerun_count: 2,
            stress_test_duration_seconds: 30,
            stress_test_multiplier: 10,
        }
    }
}
