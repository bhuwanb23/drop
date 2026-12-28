//! Tools Layer: the `Tool` trait, execution context, and output types
//! (sub-phase 2.4). Real tool implementations land in Phase 3 (per this
//! crate's original charter); 2.4 ships the trait surface plus `StubTool`
//! registrations so the session dispatcher and round manager can be built
//! and tested end-to-end against fake/stub executors.

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;
use std::sync::Arc;

use agent_core::trace::Tracer;
use agent_core::types::{EsceLayer, SessionId};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

/// Everything a tool needs beyond its arguments. Constructed once per
/// session by the harness and passed to every execution. Phase is *not*
/// carried here in 2.4: phase-scope enforcement is the dispatcher's job
/// (before execution), so tools never see out-of-phase calls. Knowledge
/// handles (DB connection, GCD, ReadCache, SAMI graph) join this context
/// with the real implementations in Phase 3.
#[derive(Clone)]
pub struct ToolContext {
    pub session_id: SessionId,
    pub project_root: PathBuf,
    pub tracer: Arc<Tracer>,
    pub turn: Arc<AtomicU32>,
}

/// Structured output content of a tool execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToolContent {
    Json(Value),
    Text(String),
    Empty,
}

impl ToolContent {
    /// The value form injected (before outcome wrapping) into the
    /// conversation and traced.
    pub fn to_value(&self) -> Value {
        match self {
            Self::Json(value) => value.clone(),
            Self::Text(text) => Value::String(text.clone()),
            Self::Empty => Value::Null,
        }
    }

    /// Rough token estimate (chars/3), for context-budget accounting.
    pub fn token_estimate(&self) -> u32 {
        let text = match self {
            Self::Json(value) => value.to_string(),
            Self::Text(text) => text.clone(),
            Self::Empty => String::new(),
        };
        u32::try_from(text.chars().count().div_ceil(3)).unwrap_or(u32::MAX)
    }
}

/// Side-band facts about an execution that the model may or may not need.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolMetadata {
    /// ESCE classification passthrough (classifier itself is Phase 11).
    pub esce_layer: Option<EsceLayer>,
    /// Whether the model may proceed to edit code after this result.
    pub edit_authorized: Option<bool>,
    /// `run_command` exit code when applicable.
    pub exit_code: Option<i32>,
    /// Tool-specific extras (scores, summaries) as opaque JSON.
    pub extra: Value,
}

/// One tool execution's structured result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolOutput {
    pub tool_name: String,
    /// Stamped by the dispatcher from `ParsedToolCall.call_id` (tools do
    /// not see the id; the dispatcher owns call/result correlation).
    pub call_id: Uuid,
    pub content: ToolContent,
    /// SHA-256 of the canonical content JSON, filled by the dispatcher
    /// (the tracer recomputes the same hash for the trace row).
    pub evidence_hash: String,
    pub is_cache_hit: bool,
    pub stage_reached: u8,
    pub metadata: ToolMetadata,
    pub token_estimate: u32,
}

impl ToolOutput {
    pub fn new(tool_name: impl Into<String>, content: ToolContent) -> Self {
        let token_estimate = content.token_estimate();
        Self {
            tool_name: tool_name.into(),
            call_id: Uuid::nil(),
            content,
            evidence_hash: String::new(),
            is_cache_hit: false,
            stage_reached: 6,
            metadata: ToolMetadata::default(),
            token_estimate,
        }
    }

    pub fn with_metadata(mut self, metadata: ToolMetadata) -> Self {
        self.metadata = metadata;
        self
    }

    pub fn with_stage_reached(mut self, stage: u8) -> Self {
        self.stage_reached = stage;
        self
    }
}

/// Failure category of a tool execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolErrorKind {
    Execution,
    NotFound,
    Semantic,
    Permission,
    Internal,
}

/// A tool that ran but failed (validation/permission failures are
/// dispatcher outcomes, never `ToolError`s).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolError {
    pub kind: ToolErrorKind,
    pub message: String,
    pub esce_layer: Option<EsceLayer>,
}

impl ToolError {
    pub fn execution(message: impl Into<String>) -> Self {
        Self {
            kind: ToolErrorKind::Execution,
            message: message.into(),
            esce_layer: None,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            kind: ToolErrorKind::NotFound,
            message: message.into(),
            esce_layer: None,
        }
    }

    pub fn with_esce_layer(mut self, layer: EsceLayer) -> Self {
        self.esce_layer = Some(layer);
        self
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ToolError {}

/// A callable tool. Implementations are synchronous in 2.4 (the
/// knowledge-crate APIs they will wrap are sync); the dispatcher runs
/// them on the caller's task.
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn execute(&self, arguments: &Value, ctx: &ToolContext) -> Result<ToolOutput, ToolError>;
}

/// Placeholder executor registered for every catalog tool in 2.4.
/// Echoes its name and arguments so round-trip tests can assert routing;
/// replaced by real implementations in Phase 3.
#[derive(Debug, Clone)]
pub struct StubTool {
    name: String,
}

impl StubTool {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

impl Tool for StubTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn execute(&self, arguments: &Value, _ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput::new(
            self.name.clone(),
            ToolContent::Json(json!({
                "stub": true,
                "tool": self.name,
                "arguments": arguments,
            })),
        ))
    }
}
