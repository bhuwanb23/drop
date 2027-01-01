//! SIM (Session Integrity Monitor) pipeline — Phase 4.1 chassis.
//!
//! [`SIMRunner`] runs the ordered 7-layer check pipeline once per
//! EXECUTE turn under a millisecond budget, records the aggregate
//! verdict to the trace, and hands context modifications back to the
//! main loop for assembly. All seven checks are `Pass` stubs in 4.1;
//! real checks land in 4.2–4.9 without runner changes.

pub mod anchor_text;
pub mod context;
pub mod flae;
pub mod flae_detail;
pub mod mlld;
pub mod mlld_detect;
pub mod mlld_search;
pub mod pevg;
pub mod plan_anchor;
pub mod retry;
pub mod runner;
pub mod signals;
pub mod stub;
pub mod teccs;
pub mod types;

pub use mlld::MlldConfig;
pub use plan_anchor::PlanAnchorConfig;
pub use retry::RetryPolicy;
pub use runner::SIMRunner;
pub use stub::StubCheck;
pub use teccs::TeccsConfig;
pub use types::{
    CheckOutcome, CheckResult, CheckpointTrigger, ContextModification, FailureLayer, LoopSignal,
    SIMAction, SIMCheck, SIMContext, SimOutcome, SimRunVerdict, SkipReason, ToolCallRecord,
    TraceRecent, FROZEN_SOLUTION_HINT,
};
