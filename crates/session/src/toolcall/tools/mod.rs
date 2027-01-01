//! Real tool implementations (sub-phase 3.3): service structs
//! registered into the session `ToolRegistry`, replacing the 2.4
//! stubs. Each tool holds the Arc-shared services it needs
//! (database, hybrid searcher, GCD, ReadCache) — `tools::ToolContext`
//! stays the small per-call context it was in 2.4 (session id,
//! project root, tracer, turn counter); phase scope is the
//! dispatcher's Stage 0 job, never the tool's.

pub mod edit;
pub mod git;
pub mod knowledge;
pub mod process;
pub mod runtests;
pub mod schema;
pub mod task_complete;

use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::Connection;
use serde_json::{json, Value};
use tools::{ToolContent, ToolOutput};

// `::knowledge` (leading `::`): the sibling `mod knowledge` above
// would otherwise shadow the extern crate in these paths.
use ::knowledge::gcd::GcdLayer;
use ::knowledge::hybrid::HybridSearcher;
use ::knowledge::readcache::ReadCache;

use super::registry::ToolRegistry;
use super::schemas::ALL_TOOL_NAMES;
use crate::pha::sim::preflight_gate::PreflightGate;

/// Shared services handed to every real tool at registration.
/// Constructed once per session by run.rs.
#[derive(Clone)]
pub struct ToolServices {
    /// Knowledge-graph / trace database (locked per call).
    pub conn: Arc<Mutex<Connection>>,
    /// GCD delivery layer (file/entity content budgets).
    pub gcd: Arc<GcdLayer>,
    /// Session file ReadCache.
    pub read_cache: Arc<ReadCache>,
    /// Hybrid BM25 + semantic searcher.
    pub searcher: Arc<HybridSearcher>,
    /// GCD file token budget passed to read_tools::get_file.
    pub file_max_tokens: u32,
    /// Layer-5 pre-flight gate for edit/create tools (4.7);
    /// shared with the loop via SessionLoopParams.
    pub preflight_gate: Arc<PreflightGate>,
}

impl ToolServices {
    /// Poison-tolerant connection lock (tools never panic on a
    /// poisoned mutex mid-session).
    pub fn lock_conn(&self) -> MutexGuard<'_, Connection> {
        match self.conn.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// The real registry: all 16 catalog tools in catalog order.
pub fn real_registry(services: ToolServices) -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(knowledge::SearchCodeTool::new(services.clone())));
    registry.register(Arc::new(knowledge::GetEntityTool::new(services.clone())));
    registry.register(Arc::new(knowledge::GetFileTool::new(services.clone())));
    registry.register(Arc::new(knowledge::GetCallersTool::new(services.clone())));
    registry.register(Arc::new(schema::GetDependenciesTool::new(services.clone())));
    registry.register(Arc::new(schema::GetSchemaTool::new(services.clone())));
    registry.register(Arc::new(schema::ListFilesTool::new(services.clone())));
    registry.register(Arc::new(process::RunCommandTool));
    registry.register(Arc::new(edit::EditFileTool::new(services.clone())));
    registry.register(Arc::new(edit::CreateFileTool::new(services.clone())));
    registry.register(Arc::new(runtests::RunTestsTool));
    registry.register(Arc::new(git::GitStatusTool));
    registry.register(Arc::new(git::GitDiffTool));
    registry.register(Arc::new(git::GitCommitTool::new(services.clone())));
    registry.register(Arc::new(process::InstallPackageTool));
    registry.register(Arc::new(task_complete::TaskCompleteTool::new(services)));
    debug_assert_eq!(registry.len(), ALL_TOOL_NAMES.len());
    registry
}

/// First string argument among `keys` (catalog name first, then
/// guide aliases — the 2.4 wire catalog is the primary contract).
pub(super) fn arg_str<'a>(args: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| args.get(*key).and_then(Value::as_str))
}

pub(super) fn arg_bool(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

pub(super) fn arg_u32(args: &Value, key: &str, default: u32) -> u32 {
    args.get(key)
        .and_then(Value::as_u64)
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
        .unwrap_or(default)
}

/// Ok-wrapped handled-error output (guide error-JSON shape) for
/// cases the tool itself resolves (not-found, validation, denied).
pub(super) fn error_output(
    tool: &str,
    error_type: &str,
    message: impl Into<String>,
    suggestion: Option<&str>,
) -> ToolOutput {
    let mut object = json!({
        "status": "error",
        "error_type": error_type,
        "tool": tool,
        "message": message.into(),
    });
    if let Some(suggestion) = suggestion {
        object["suggestion"] = json!(suggestion);
    }
    ToolOutput::new(tool.to_string(), ToolContent::Json(object))
}

pub(super) fn json_output(tool: &str, value: Value) -> ToolOutput {
    ToolOutput::new(tool.to_string(), ToolContent::Json(value))
}
