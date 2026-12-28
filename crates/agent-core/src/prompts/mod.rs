//! Compile-time prompt constants (sub-phase 3.2).
//!
//! Prompts are part of the binary: versioned with the code, identical
//! on every machine, and immune to config-level tampering. Changing a
//! prompt is a code change — reviewed and tested like any other.

pub mod base;
pub mod execute;
pub mod orient;
pub mod pinned;
pub mod plan;
pub mod verify;

pub use base::BASE_SYSTEM;
pub use execute::{EXECUTE_SYSTEM, EXECUTE_TASK_CONTEXT_TEMPLATE};
pub use orient::{ORIENT_SYSTEM, ORIENT_TASK_CONTEXT_TEMPLATE};
pub use pinned::PINNED_BUFFER_TEMPLATE;
pub use plan::{
    PLAN_A_STEP, PLAN_B_STEP, PLAN_COMBINED_STEP, PLAN_C_STEP, PLAN_SYSTEM,
    PLAN_TASK_CONTEXT_TEMPLATE,
};
pub use verify::{VERIFY_SYSTEM, VERIFY_TASK_CONTEXT_TEMPLATE};

use crate::types::Phase;

/// Prompt-set version, stored on each session row at creation.
/// Increment whenever any prompt constant changes; resumed sessions
/// (Phase 4) must keep the prompt set they were created with.
pub const CURRENT_PROMPT_VERSION: i64 = 3;

/// The Layer-2 phase system prompt for `phase`.
pub fn phase_system_prompt(phase: Phase) -> &'static str {
    match phase {
        Phase::Orient => ORIENT_SYSTEM,
        Phase::Plan => PLAN_SYSTEM,
        Phase::Execute => EXECUTE_SYSTEM,
        Phase::Verify => VERIFY_SYSTEM,
    }
}
