//! Model retry rule (4.4): the policy half of FLAE. FLAE
//! classifies a failure; this module decides, for a `LAYER_2`
//! (capability) failure, whether the next EXECUTE model call may
//! escalate one tier — the Phase 8 EGCE cascade in preview form.
//! Pure: eligibility is evaluated from ctx snapshots; the loop
//! owns the counters and applies the outcome (4.3 pattern).

use agent_core::config::PhasesConfig;
use agent_core::types::BudgetState;

/// Highest model tier in the escalation ladder (4.4 preview).
pub const MAX_TIER: u8 = 3;

/// Tier EXECUTE runs at without a pending escalation (4.4 user
/// decision: normal EXECUTE = Tier 2, escalate 2→3; Tier 1 stays
/// ORIENT/VERIFY).
pub const NORMAL_EXECUTE_TIER: u8 = 2;

/// Retry-rule parameters from `[phases]` (guide defaults 2/4/1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Max escalations triggered for a single TDG node.
    pub max_retries_per_node: u8,
    /// Max escalations across the whole session.
    pub max_retries_per_session: u8,
    /// Turns to hold the escalated tier before reverting to the
    /// normal routing (1 = the escalated turn only).
    pub cooldown_turns_after_escalation: u8,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries_per_node: 2,
            max_retries_per_session: 4,
            cooldown_turns_after_escalation: 1,
        }
    }
}

impl RetryPolicy {
    pub fn from_phases(phases: &PhasesConfig) -> Self {
        Self {
            max_retries_per_node: phases.flae_max_retries_per_node,
            max_retries_per_session: phases.flae_max_retries_per_session,
            cooldown_turns_after_escalation: phases.flae_escalation_cooldown_turns,
        }
    }
}

/// Why the retry rule declined to escalate a LAYER_2 failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExhaustionReason {
    /// Already at the maximum tier (cannot escalate further).
    TierMax,
    /// Per-node retry budget used up.
    NodeBudget,
    /// Per-session retry budget used up.
    SessionBudget,
    /// Budget state suppresses escalation (Warning/Critical/Exhausted).
    BudgetPressure,
}

impl ExhaustionReason {
    pub fn describe(self) -> &'static str {
        match self {
            Self::TierMax => "already at maximum tier",
            Self::NodeBudget => "per-node retry budget exhausted",
            Self::SessionBudget => "session retry budget exhausted",
            Self::BudgetPressure => "budget pressure",
        }
    }
}

/// Evaluate the retry rule for one LAYER_2 failure. `Ok(to_tier)`
/// when escalation is permitted, `Err(reason)` otherwise. Order
/// mirrors the guide: tier ceiling, per-node budget, session
/// budget, then budget pressure.
pub fn evaluate(
    policy: &RetryPolicy,
    current_tier: u8,
    retry_count_this_node: u8,
    retry_count_this_session: u8,
    budget_state: BudgetState,
) -> Result<u8, ExhaustionReason> {
    if current_tier >= MAX_TIER {
        return Err(ExhaustionReason::TierMax);
    }
    if retry_count_this_node >= policy.max_retries_per_node {
        return Err(ExhaustionReason::NodeBudget);
    }
    if retry_count_this_session >= policy.max_retries_per_session {
        return Err(ExhaustionReason::SessionBudget);
    }
    if matches!(
        budget_state,
        BudgetState::Warning | BudgetState::Critical | BudgetState::Exhausted
    ) {
        return Err(ExhaustionReason::BudgetPressure);
    }
    Ok(current_tier + 1)
}
