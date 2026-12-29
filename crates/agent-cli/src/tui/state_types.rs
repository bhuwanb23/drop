//! Small state value types split out of `state` (sub-phase 3.9).

use agent_core::trace::PopupKind;
use agent_core::types::Phase;

/// TDG progress lists for the info panel task overview (3.9).
#[derive(Debug, Clone, Default)]
pub struct TdgProgressState {
    pub total_nodes: usize,
    pub completed_nodes: usize,
    pub completed_node_names: Vec<String>,
    pub current_node_name: String,
    pub remaining_node_names: Vec<String>,
}

/// Blocking popup shown over the main display (3.9).
#[derive(Debug, Clone, PartialEq)]
pub enum PopupState {
    ConfirmCommand { command: String, tier: u8 },
    ImpossibilityDeclared { summary: String },
    ConsistencyWarning { warnings: Vec<String> },
}

impl PopupState {
    pub fn from_kind(kind: PopupKind) -> Self {
        match kind {
            PopupKind::ConfirmCommand { command, tier } => {
                PopupState::ConfirmCommand { command, tier }
            }
            PopupKind::ImpossibilityDeclared { summary } => {
                PopupState::ImpossibilityDeclared { summary }
            }
            PopupKind::ConsistencyWarning { warnings } => {
                PopupState::ConsistencyWarning { warnings }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct TierModels {
    pub tier1: String,
    pub tier2: String,
    pub tier3: String,
}

/// Tier that serves a phase (mirrors the client routing table:
/// Orient/Verify = tier1, Plan = tier2, Execute = tier3).
pub fn tier_for_phase(phase: Phase) -> u8 {
    match phase {
        Phase::Orient | Phase::Verify => 1,
        Phase::Plan => 2,
        Phase::Execute => 3,
    }
}
