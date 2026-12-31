//! SIM (Session Integrity Monitor) pipeline — Phase 4.1 chassis.
//!
//! [`SIMRunner`] runs the ordered 7-layer check pipeline once per
//! EXECUTE turn under a millisecond budget, records the aggregate
//! verdict to the trace, and hands context modifications back to the
//! main loop for assembly. All seven checks are `Pass` stubs in 4.1;
//! real checks land in 4.2–4.9 without runner changes.

pub mod context;
pub mod runner;
pub mod stub;
pub mod types;

pub use runner::SIMRunner;
pub use stub::StubCheck;
pub use types::{
    CheckResult, ContextModification, SIMAction, SIMCheck, SIMContext, SimOutcome, SimRunVerdict,
    SkipReason, TraceRecent,
};
