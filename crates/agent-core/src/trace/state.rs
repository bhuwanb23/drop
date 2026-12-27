//! Structured state updates sent to the TUI beside log entries.

use serde::{Deserialize, Serialize};

use crate::types::{BudgetState, Phase};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StateUpdate {
    PhaseChanged(Phase),
    Turns {
        current: u32,
        max: u32,
        total: u32,
    },
    BudgetUpdated {
        used: u32,
        total: u32,
        state: BudgetState,
    },
    PevgUpdated(f32),
    ToolStarted(String),
    ToolEnded,
    Entity {
        name: String,
        done: u32,
        total: u32,
    },
}
