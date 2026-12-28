//! Structured output for the PLAN phase (sub-phase 2.5): schema
//! derivation/compression, PLAN prompting, post-hoc validation with
//! auto-corrections, the correction protocol, the extraction fallback,
//! and the non-streaming `call_complete_structured` transport.

pub mod call;
pub mod correct;
pub mod extract;
pub mod partial;
pub mod prompt;
pub mod schema;
pub mod validate;

pub use call::{call_complete_structured, StructuredCallOptions, StructuredResponse};
