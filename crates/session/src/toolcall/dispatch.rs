//! The tool call dispatcher (sub-phase 2.4): phase-scope authorization,
//! argument validation, TRL pipeline seams (stages 0/1 done here, stage 3
//! session-memo cache, stage 6 execution), task_complete gate and
//! confirmation policy hooks, and TOOL_CALL/TOOL_RESULT trace emission.
//! Stages 2/4/5 are no-ops behind their stage numbers until their phases
//! land.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use agent_core::trace::{TraceEvent, Tracer};
use agent_core::types::{EsceLayer, Phase};
use rusqlite::Connection;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tools::{ToolContext, ToolError, ToolErrorKind, ToolOutput};

use knowledge::readcache::ReadCache;

use super::inject::serialize_outcome_value;
use super::registry::{Stage0Result, ToolRegistry};
use super::schemas::{authorized_tools, tool_definition};
use super::validate::{schema_reminder, validate_args, ValidationFailure};
use crate::ollama::llm::ParsedToolCall;
use crate::pha::dde::unmet_criteria;

/// One unmet Definition-of-Done criterion (Phase 5 fills real checks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmetCriterion {
    pub criterion: String,
    pub detail: String,
}

/// Pre-flight gate for `task_complete` (DDE, Phase 5). The production
/// default rejects everything until the DDE exists.
pub trait TaskCompleteGate: Send + Sync {
    fn check(&self, call: &ParsedToolCall, ctx: &ToolContext) -> Result<(), Vec<UnmetCriterion>>;
}

/// Default gate: DDE not built yet, so task completion is never accepted.
pub struct RejectAllGate;

impl TaskCompleteGate for RejectAllGate {
    fn check(&self, _call: &ParsedToolCall, _ctx: &ToolContext) -> Result<(), Vec<UnmetCriterion>> {
        let detail = "not yet verified (DDE arrives in Phase 5)".to_string();
        Err(
            ["ENTITY_EDITED", "CALLER_UPDATED", "TESTS_PASS", "LINT_PASS"]
                .iter()
                .map(|criterion| UnmetCriterion {
                    criterion: criterion.to_string(),
                    detail: detail.clone(),
                })
                .collect(),
        )
    }
}

/// MVP gate (sub-phase 3.1): `task_complete` is always accepted;
/// the PHA loop tracks edited-files/tests-observed itself. The
/// full DDE criteria arrive in Phase 5.
pub struct AllowAllGate;

impl TaskCompleteGate for AllowAllGate {
    fn check(&self, _call: &ParsedToolCall, _ctx: &ToolContext) -> Result<(), Vec<UnmetCriterion>> {
        Ok(())
    }
}

/// MVP DDE gate (sub-phase 3.3): ENTITY_EDITED + TESTS_PASS read
/// from the action trace — the same `missing_criteria` the
/// `task_complete` tool reports, so gate and verdict always agree.
pub struct DdeGate {
    pub conn: Arc<Mutex<Connection>>,
}

impl TaskCompleteGate for DdeGate {
    fn check(&self, call: &ParsedToolCall, ctx: &ToolContext) -> Result<(), Vec<UnmetCriterion>> {
        let summary = call
            .arguments
            .get("summary")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if summary.trim().is_empty() {
            return Err(vec![UnmetCriterion {
                criterion: "SUMMARY_REQUIRED".to_string(),
                detail: "task_complete rejected: summary is empty.                          Provide a one-paragraph description of what was accomplished."
                    .to_string(),
            }]);
        }
        let conn = match self.conn.lock() {
            Ok(conn) => conn,
            Err(poisoned) => poisoned.into_inner(),
        };
        let unmet = unmet_criteria(&conn, &ctx.session_id, &ctx.project_root);
        if unmet.is_empty() {
            Ok(())
        } else {
            Err(unmet
                .into_iter()
                .map(|(criterion, detail)| UnmetCriterion { criterion, detail })
                .collect())
        }
    }
}

/// User-confirmation seam for elevated tools (SCCAG/TUI are Phase 3+).
pub trait ConfirmationPolicy: Send + Sync {
    fn confirm(&self, tool_name: &str, arguments: &Value) -> bool;
}

/// Config-driven policy: `ci_mode_tier2_default` ("allow" → approve).
pub struct ConfigConfirmationPolicy {
    pub auto_allow: bool,
}

impl ConfirmationPolicy for ConfigConfirmationPolicy {
    fn confirm(&self, _tool_name: &str, _arguments: &Value) -> bool {
        self.auto_allow
    }
}

/// Tools that require confirmation before execution (stub SCCAG set).
pub const ELEVATED_TOOLS: [&str; 3] = ["run_command", "install_package", "git_commit"];

/// Pure read-only tools whose results may be cached by (name, args).
/// Everything else (mutating or workspace-state-dependent tools such as
/// `run_tests`/`git_diff`) is never cached: after an edit, a repeated
/// `run_tests` must re-execute against the new source.
const READ_ONLY_TOOLS: [&str; 7] = [
    "search_code",
    "get_entity",
    "get_file",
    "get_callers",
    "get_dependencies",
    "get_schema",
    "list_files",
];

/// Tools that mutate the workspace; a successful call invalidates every
/// cached read (e.g. `get_file` must not serve pre-edit content).
const MUTATING_TOOLS: [&str; 5] = [
    "edit_file",
    "create_file",
    "git_commit",
    "run_command",
    "install_package",
];

/// What the dispatcher decided for one tool call.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolCallOutcome {
    Success(ToolOutput),
    CacheHit(ToolOutput),
    PhaseViolation {
        available: Vec<String>,
        authorized_phases: Vec<Phase>,
    },
    ToolNotFound {
        name: String,
        did_you_mean: Option<String>,
        available: Vec<String>,
        current_phase: Phase,
    },
    ValidationError {
        failure: ValidationFailure,
        schema_reminder: String,
    },
    Rejected {
        unmet: Vec<UnmetCriterion>,
    },
    Cancelled {
        reason: String,
    },
    LoopDetected {
        message: String,
    },
    ExecutionError {
        error: ToolError,
    },
}

impl ToolCallOutcome {
    pub fn stage_reached(&self) -> u8 {
        match self {
            Self::PhaseViolation { .. } | Self::ToolNotFound { .. } => 0,
            Self::ValidationError { .. } => 1,
            Self::CacheHit(_) => 3,
            Self::Rejected { .. } | Self::Cancelled { .. } | Self::LoopDetected { .. } => 5,
            Self::Success(_) | Self::ExecutionError { .. } => 6,
        }
    }

    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success(_) | Self::CacheHit(_))
    }

    pub fn esce_layer(&self) -> Option<EsceLayer> {
        match self {
            Self::Success(output) | Self::CacheHit(output) => output.metadata.esce_layer,
            Self::ExecutionError { error } => error.esce_layer,
            _ => None,
        }
    }

    pub fn error_message(&self) -> Option<String> {
        match self {
            Self::Success(_) | Self::CacheHit(_) => None,
            Self::PhaseViolation { available, .. } => {
                Some(format!("available tools: {}", available.join(", ")))
            }
            Self::ToolNotFound { name, .. } => Some(format!("tool '{name}' does not exist")),
            Self::ValidationError { failure, .. } => Some(failure.message.clone()),
            Self::Rejected { .. } => Some("DDE criteria not met".to_string()),
            Self::Cancelled { reason } => Some(reason.clone()),
            Self::LoopDetected { message } => Some(message.clone()),
            Self::ExecutionError { error } => Some(error.message.clone()),
        }
    }
}

/// Validates, routes, traces, and executes tool calls.
pub struct Dispatcher {
    registry: ToolRegistry,
    cache: Mutex<HashMap<(String, String), ToolOutput>>,
    gate: Arc<dyn TaskCompleteGate>,
    policy: Arc<dyn ConfirmationPolicy>,
    tracer: Arc<Tracer>,
    read_cache: Option<Arc<ReadCache>>,
}

impl Dispatcher {
    pub fn new(
        registry: ToolRegistry,
        gate: Arc<dyn TaskCompleteGate>,
        policy: Arc<dyn ConfirmationPolicy>,
        tracer: Arc<Tracer>,
    ) -> Self {
        Self {
            registry,
            cache: Mutex::new(HashMap::new()),
            gate,
            policy,
            tracer,
            read_cache: None,
        }
    }

    /// Attach the session ReadCache so the SIM pipeline can include it
    /// in its per-turn context (sub-phase 4.1). The tools already share
    /// this same Arc via `ToolServices`; this only exposes it here.
    pub fn set_read_cache(&mut self, read_cache: Arc<ReadCache>) {
        self.read_cache = Some(read_cache);
    }

    /// The attached session ReadCache, if any (4.1).
    pub fn read_cache(&self) -> Option<Arc<ReadCache>> {
        self.read_cache.clone()
    }

    /// Production defaults: reject-all DDE gate + CI-config confirmation.
    pub fn with_defaults(registry: ToolRegistry, tracer: Arc<Tracer>, ci_auto_allow: bool) -> Self {
        Self::new(
            registry,
            Arc::new(RejectAllGate),
            Arc::new(ConfigConfirmationPolicy {
                auto_allow: ci_auto_allow,
            }),
            tracer,
        )
    }

    /// MVP defaults (sub-phase 3.1): same as [`Self::with_defaults`]
    /// except `task_complete` is always accepted — the full DDE
    /// criteria gate arrives in Phase 5. The PHA loop applies its
    /// own MVP completion logic (edited + tests observed) on top.
    pub fn with_mvp_defaults(
        registry: ToolRegistry,
        tracer: Arc<Tracer>,
        ci_auto_allow: bool,
    ) -> Self {
        Self::new(
            registry,
            Arc::new(AllowAllGate),
            Arc::new(ConfigConfirmationPolicy {
                auto_allow: ci_auto_allow,
            }),
            tracer,
        )
    }

    /// Production wiring (sub-phase 3.3): the MVP trace-based DDE
    /// gate over the project's shared connection. The 3.1 loop
    /// tests keep using `with_mvp_defaults` (AllowAllGate).
    pub fn with_dde_defaults(
        registry: ToolRegistry,
        tracer: Arc<Tracer>,
        conn: Arc<Mutex<Connection>>,
        ci_auto_allow: bool,
    ) -> Self {
        Self::new(
            registry,
            Arc::new(DdeGate { conn }),
            Arc::new(ConfigConfirmationPolicy {
                auto_allow: ci_auto_allow,
            }),
            tracer,
        )
    }

    pub fn registry(&self) -> &ToolRegistry {
        &self.registry
    }

    /// Replace the confirmation policy (sub-phase 3.9: the TUI
    /// popup policy in interactive mode).
    pub fn with_confirmation_policy(mut self, policy: Arc<dyn ConfirmationPolicy>) -> Self {
        self.policy = policy;
        self
    }

    /// Route one parsed tool call. Always emits both trace events;
    /// never panics on model-supplied input.
    pub fn dispatch(
        &self,
        call: &ParsedToolCall,
        phase: Phase,
        turn_number: u32,
        ctx: &ToolContext,
    ) -> ToolCallOutcome {
        let started = Instant::now();
        let _ = self.tracer.record(TraceEvent::ToolCalled {
            call_id: call.call_id,
            tool_name: call.tool_name.clone(),
            parameters: call.arguments.clone(),
            phase,
            turn_number,
        });
        let outcome = self.dispatch_inner(call, phase, ctx);
        let _ = self.tracer.record(TraceEvent::ToolResultReceived {
            call_id: call.call_id,
            tool_name: call.tool_name.clone(),
            trl_stage_reached: outcome.stage_reached(),
            success: outcome.is_success(),
            output: serialize_outcome_value(call, &outcome, phase),
            error: outcome.error_message(),
            esce_layer: outcome.esce_layer(),
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            cache_hit: matches!(outcome, ToolCallOutcome::CacheHit(_)),
        });
        outcome
    }

    fn dispatch_inner(
        &self,
        call: &ParsedToolCall,
        phase: Phase,
        ctx: &ToolContext,
    ) -> ToolCallOutcome {
        // Stage 0 (sub-phase 3.3): alias resolution + scope check
        // in the registry; the canonical name flows downstream.
        let canonical = match self.registry.stage0_check(call.tool_name.as_str(), phase) {
            Stage0Result::Authorized { canonical } => canonical,
            Stage0Result::ToolNotFound { name, did_you_mean } => {
                return ToolCallOutcome::ToolNotFound {
                    name,
                    did_you_mean,
                    available: authorized_tools(phase)
                        .iter()
                        .map(|tool| tool.to_string())
                        .collect(),
                    current_phase: phase,
                };
            }
            Stage0Result::PhaseViolation {
                authorized_phases, ..
            } => {
                return ToolCallOutcome::PhaseViolation {
                    available: authorized_tools(phase)
                        .iter()
                        .map(|tool| tool.to_string())
                        .collect(),
                    authorized_phases,
                };
            }
        };
        let tool_name = canonical.as_str();
        let Some(tool) = self.registry.get(tool_name) else {
            return ToolCallOutcome::ExecutionError {
                error: ToolError {
                    kind: ToolErrorKind::Internal,
                    message: format!("tool '{tool_name}' is authorized but not registered"),
                    esce_layer: None,
                },
            };
        };
        let Some(definition) = tool_definition(tool_name) else {
            return ToolCallOutcome::ExecutionError {
                error: ToolError {
                    kind: ToolErrorKind::Internal,
                    message: format!("tool '{tool_name}' has no schema definition"),
                    esce_layer: None,
                },
            };
        };
        if let Err(failure) = validate_args(&definition, &call.arguments) {
            let reminder = schema_reminder(&definition);
            return ToolCallOutcome::ValidationError {
                failure,
                schema_reminder: reminder,
            };
        }
        let cacheable = READ_ONLY_TOOLS.contains(&tool_name);
        let cache_key = (tool_name.to_string(), call.arguments.to_string());
        if cacheable {
            if let Ok(cache) = self.cache.lock() {
                if let Some(mut hit) = cache.get(&cache_key).cloned() {
                    hit.call_id = call.call_id;
                    hit.is_cache_hit = true;
                    hit.stage_reached = 3;
                    return ToolCallOutcome::CacheHit(hit);
                }
            }
        }
        if tool_name == "task_complete" {
            if let Err(unmet) = self.gate.check(call, ctx) {
                return ToolCallOutcome::Rejected { unmet };
            }
        }
        if phase == Phase::Verify && tool_name == "run_command" {
            let command = call
                .arguments
                .get("command")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if !crate::pha::dde::is_lint_command(command) {
                return ToolCallOutcome::ExecutionError {
                    error: ToolError {
                        kind: ToolErrorKind::Permission,
                        message: format!(
                            "run_command is lint-only in VERIFY; allowed prefixes: {}; got: {command}",
                            crate::pha::dde::LINT_COMMAND_PREFIXES.join(", ")
                        ),
                        esce_layer: None,
                    },
                };
            }
        }
        if ELEVATED_TOOLS.contains(&tool_name) && !self.policy.confirm(tool_name, &call.arguments) {
            return ToolCallOutcome::Cancelled {
                reason: "User declined to execute this command".to_string(),
            };
        }
        match tool.execute(&call.arguments, ctx) {
            Ok(mut output) => {
                output.call_id = call.call_id;
                output.evidence_hash = evidence_hash_for(&output);
                if MUTATING_TOOLS.contains(&tool_name) {
                    if let Ok(mut cache) = self.cache.lock() {
                        cache.clear();
                    }
                } else if cacheable {
                    if let Ok(mut cache) = self.cache.lock() {
                        cache.insert(cache_key, output.clone());
                    }
                }
                ToolCallOutcome::Success(output)
            }
            Err(error) => ToolCallOutcome::ExecutionError { error },
        }
    }
}

fn evidence_hash_for(output: &ToolOutput) -> String {
    let text = serde_json::to_string(&output.content.to_value()).unwrap_or_default();
    let digest = Sha256::digest(text.as_bytes());
    format!("{digest:x}")
}
