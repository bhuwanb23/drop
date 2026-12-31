//! Action trace, TUI log entries, and PEVG computation.

pub mod event;
pub mod format;
mod format_helpers;
pub mod log;
pub mod pevg;
pub mod row;
pub mod session;
pub mod state;
pub mod tracer;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_events;

pub use event::{
    CompactionTrigger, EilAction, EilFindingType, GitOperation, ModelResponseType,
    PhaseTransitionReason, SimLayerTrace, SimVerdict, TraceEvent,
};
pub use log::{LogEntry, LogTag};
pub use pevg::{compute_pevg, pevg_band, pevg_formula, PevgResult};
pub use row::{canonical_json, sha256_hex};
pub use session::{create_session, create_session_with_tiers, SessionInfo, SessionTiers};
pub use state::{PopupKind, StateUpdate};
pub use tracer::Tracer;
