//! Tool calling (sub-phase 2.4): dispatcher, validation, conversation
//! injection, and the multi-tool round manager built on 2.3's
//! `ParsedToolCall` + `LLMClient`. Tool implementations themselves live
//! in the `tools` crate (stubs until Phase 3); this module owns routing,
//! observability, and history correctness.

pub mod dispatch;
pub mod inject;
pub mod registry;
pub mod round;
pub mod schemas;
pub mod tools;
pub mod validate;

pub use dispatch::{
    ConfigConfirmationPolicy, ConfirmationPolicy, Dispatcher, RejectAllGate, TaskCompleteGate,
    ToolCallOutcome, UnmetCriterion,
};
pub use registry::{stub_registry, ToolRegistry};
pub use round::{run_turn, TurnOutcome};
