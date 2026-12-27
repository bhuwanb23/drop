use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BudgetConfig {
    pub simple_task_tokens: u32,
    pub moderate_task_tokens: u32,
    pub complex_task_tokens: u32,
    pub max_task_tokens: u32,
    pub warn_threshold: f32,
    pub critical_threshold: f32,
    pub exhausted_threshold: f32,
    pub circuit_breaker_soft: u32,
    pub circuit_breaker_medium: u32,
    pub circuit_breaker_hard: u32,
}

impl Default for BudgetConfig {
    fn default() -> Self {
        Self {
            simple_task_tokens: 15000,
            moderate_task_tokens: 35000,
            complex_task_tokens: 75000,
            max_task_tokens: 150000,
            warn_threshold: 0.60,
            critical_threshold: 0.80,
            exhausted_threshold: 0.95,
            circuit_breaker_soft: 3,
            circuit_breaker_medium: 5,
            circuit_breaker_hard: 10,
        }
    }
}
