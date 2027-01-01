//! Map a `TraceEvent` to the columns and payload of one `action_trace` row.

use sha2::{Digest, Sha256};

use crate::types::{ActionType, EsceLayer, FailureClass, Phase, Severity, TestStatus};

use super::event::{EilAction, SimVerdict, TraceEvent};

pub const MAX_TOOL_OUTPUT_BYTES: usize = 10 * 1024;
pub const PREVIEW_CHARS: usize = 500;

#[derive(Debug, Clone)]
pub struct RowData {
    pub action_type: ActionType,
    pub tool_name: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_input: Option<String>,
    pub tool_output: Option<String>,
    pub payload: String,
    pub evidence_hash: Option<String>,
    pub esce_layer: Option<EsceLayer>,
    pub sim_check: Option<String>,
    pub sim_verdict: Option<String>,
    pub pevg_score: Option<f32>,
    pub forward_signals: u32,
    pub backward_signals: u32,
    pub tokens_this_turn: Option<u32>,
    pub duration_ms: Option<u64>,
    pub notes: Option<String>,
    /// Full canonical tool output bytes when the output exceeded 10KB.
    pub large_payload: Option<Vec<u8>>,
}

pub fn build_row(event: &TraceEvent, _current_phase: Phase, _current_turn: u32) -> RowData {
    let (forward_signals, backward_signals) = signals_for(event);
    let action_type = action_type_for(event);
    let payload = payload_for(event);

    let mut row = RowData {
        action_type,
        tool_name: tool_name_for(event),
        tool_call_id: call_id_for(event),
        tool_input: None,
        tool_output: None,
        payload,
        evidence_hash: None,
        esce_layer: esce_for(event),
        sim_check: None,
        sim_verdict: None,
        pevg_score: None,
        forward_signals,
        backward_signals,
        tokens_this_turn: None,
        duration_ms: None,
        notes: None,
        large_payload: None,
    };

    match event {
        TraceEvent::ToolCalled { parameters, .. } => {
            let text = canonical_json(parameters);
            row.evidence_hash = Some(sha256_hex(text.as_bytes()));
            row.tool_input = Some(text);
        }
        TraceEvent::ToolResultReceived {
            output,
            duration_ms,
            ..
        } => {
            let full = canonical_json(output);
            let bytes = full.as_bytes();
            row.evidence_hash = Some(sha256_hex(bytes));
            row.duration_ms = Some(*duration_ms);
            if bytes.len() > MAX_TOOL_OUTPUT_BYTES {
                let preview: String = full.chars().take(PREVIEW_CHARS).collect();
                let marker = serde_json::json!({
                    "truncated": true,
                    "size_bytes": bytes.len(),
                    "preview": preview,
                });
                row.tool_output = Some(marker.to_string());
                row.large_payload = Some(bytes.to_vec());
            } else {
                row.tool_output = Some(full);
            }
        }
        TraceEvent::ModelResponseReceived {
            tokens_total,
            duration_ms,
            ..
        } => {
            row.tokens_this_turn = Some(*tokens_total);
            row.duration_ms = Some(*duration_ms);
        }
        TraceEvent::ModelCallCompleted {
            total_tokens,
            stream_duration_ms,
            ..
        } => {
            row.tokens_this_turn = Some(*total_tokens);
            row.duration_ms = Some(*stream_duration_ms);
        }
        TraceEvent::SimCheckRan {
            check_name,
            verdict,
            pevg_score,
            ..
        } => {
            row.sim_check = Some(check_name.clone());
            row.sim_verdict = Some(verdict.to_string());
            row.pevg_score = Some(*pevg_score);
        }
        TraceEvent::SimRunCompleted { pevg_score, .. } => {
            row.pevg_score = *pevg_score;
        }
        TraceEvent::EilFinding {
            severity,
            action_taken,
            ..
        } => {
            if *severity == Severity::Blocker && *action_taken == EilAction::Blocked {
                row.backward_signals = row.backward_signals.saturating_add(1);
            }
        }
        _ => {}
    }

    row
}

pub fn action_type_for(event: &TraceEvent) -> ActionType {
    match event {
        TraceEvent::ToolCalled { .. } => ActionType::ToolCall,
        TraceEvent::ToolResultReceived { .. } => ActionType::ToolResult,
        TraceEvent::ModelResponseReceived { .. } => ActionType::ModelResponse,
        TraceEvent::ModelCallStarted { .. } => ActionType::ModelCallStarted,
        TraceEvent::ModelCallCompleted { .. } => ActionType::ModelCallCompleted,
        TraceEvent::SimCheckRan { .. } => ActionType::SimCheck,
        TraceEvent::SimRunCompleted { .. } => ActionType::SimRunCompleted,
        TraceEvent::ModelTierEscalation { .. } => ActionType::ModelTierEscalation,
        TraceEvent::ContextTrimmed { .. } => ActionType::ContextTrimmed,
        TraceEvent::EilFinding { .. } => ActionType::EilFinding,
        TraceEvent::BardClassification { .. }
        | TraceEvent::TigVerdict { .. }
        | TraceEvent::EosbEvent { .. }
        | TraceEvent::EsceClassified { .. }
        | TraceEvent::GitOperationPerformed { .. }
        | TraceEvent::ScsgAuditCompleted { .. } => ActionType::VisFinding,
        TraceEvent::BudgetStateChanged { .. } | TraceEvent::CircuitBreakerFired { .. } => {
            ActionType::BudgetEvent
        }
        TraceEvent::PhaseTransition { .. } => ActionType::PhaseTransition,
        TraceEvent::CompactionRan { .. } => ActionType::Compaction,
        TraceEvent::CheckpointSaved { .. } => ActionType::Checkpoint,
        TraceEvent::ImpossibilityDeclared { .. } => ActionType::ImpossibilityDeclaration,
        TraceEvent::OllamaHealthCheck { .. } => ActionType::OllamaHealthCheck,
        TraceEvent::TierAssignment { .. } => ActionType::TierAssignment,
        TraceEvent::PlanCorrectionAttempt { .. } => ActionType::PlanCorrectionAttempt,
        TraceEvent::PlanPhaseCompleted { .. } => ActionType::PlanPhaseCompleted,
        TraceEvent::EmbeddingBatchCompleted { .. } => ActionType::EmbeddingBatchCompleted,
        TraceEvent::TurnStarted { .. } => ActionType::TurnStarted,
        TraceEvent::OrientTurnStarted { .. } => ActionType::OrientTurnStarted,
        TraceEvent::OrientExtractionAttempted { .. } => ActionType::OrientExtractionAttempted,
        TraceEvent::OrientComplete { .. } => ActionType::OrientComplete,
        TraceEvent::PlanStepStarted { .. } => ActionType::PlanStepStarted,
        TraceEvent::PlanAConstraintsExtracted { .. } => ActionType::PlanAConstraintsExtracted,
        TraceEvent::PlanBValidationResult { .. } => ActionType::PlanBValidationResult,
        TraceEvent::PlanCStructuredOutputResult { .. } => ActionType::PlanCStructuredOutputResult,
        TraceEvent::PlanComplete { .. } => ActionType::PlanComplete,
        TraceEvent::ExecuteTurnStarted { .. } => ActionType::ExecuteTurnStarted,
        TraceEvent::NodeCompletionDetected { .. } => ActionType::NodeCompletionDetected,
        TraceEvent::NodeAdvanced { .. } => ActionType::NodeAdvanced,
        TraceEvent::Checkpoint { .. } => ActionType::Checkpoint,
        TraceEvent::ExecuteComplete { .. } => ActionType::ExecuteComplete,
        TraceEvent::VerifyTurnStarted { .. } => ActionType::VerifyTurnStarted,
        TraceEvent::DdeCheckCompleted { .. } => ActionType::DdeCheckCompleted,
        TraceEvent::TaskCompleteAccepted { .. } => ActionType::TaskCompleteAccepted,
        TraceEvent::TaskCompleteRejected { .. } => ActionType::TaskCompleteRejected,
        TraceEvent::SessionStarted { .. } => ActionType::SessionStart,
        TraceEvent::SessionEnded { .. } => ActionType::SessionEnd,
        TraceEvent::UserOverrideRecorded { .. } => ActionType::UserOverride,
    }
}

pub fn phase_and_turn(event: &TraceEvent, current_phase: Phase, current_turn: u32) -> (Phase, u32) {
    match event {
        TraceEvent::ToolCalled {
            phase, turn_number, ..
        } => (*phase, *turn_number),
        TraceEvent::TurnStarted {
            phase, turn_number, ..
        } => (*phase, *turn_number),
        TraceEvent::SessionStarted { .. } => (Phase::Orient, 0),
        TraceEvent::PhaseTransition { from_phase, .. } => (*from_phase, current_turn),
        _ => (current_phase, current_turn),
    }
}

fn tool_name_for(event: &TraceEvent) -> Option<String> {
    match event {
        TraceEvent::ToolCalled { tool_name, .. }
        | TraceEvent::ToolResultReceived { tool_name, .. }
        | TraceEvent::EsceClassified { tool_name, .. } => Some(tool_name.clone()),
        _ => None,
    }
}

fn call_id_for(event: &TraceEvent) -> Option<String> {
    match event {
        TraceEvent::ToolCalled { call_id, .. }
        | TraceEvent::ToolResultReceived { call_id, .. }
        | TraceEvent::EsceClassified { call_id, .. } => Some(call_id.to_string()),
        _ => None,
    }
}

fn esce_for(event: &TraceEvent) -> Option<EsceLayer> {
    match event {
        TraceEvent::ToolResultReceived { esce_layer, .. } => *esce_layer,
        TraceEvent::EsceClassified { esce_layer, .. } => Some(*esce_layer),
        _ => None,
    }
}

/// Signal contribution for this event. `SimCheckRan` carries its own counts.
pub fn signals_for(event: &TraceEvent) -> (u32, u32) {
    match event {
        TraceEvent::ToolResultReceived {
            tool_name, success, ..
        } if tool_name == "edit_file" && *success => (1, 0),
        TraceEvent::BardClassification {
            baseline_status,
            current_status,
            classification,
            ..
        } => {
            if *classification == FailureClass::NewFailure {
                (0, 3)
            } else if matches!(baseline_status, TestStatus::Fail { .. })
                && matches!(current_status, TestStatus::Pass)
            {
                (2, 0)
            } else {
                (0, 0)
            }
        }
        TraceEvent::PhaseTransition { .. } => (1, 0),
        TraceEvent::SimCheckRan {
            sim_layer,
            verdict,
            forward_signals,
            backward_signals,
            ..
        } => {
            if *forward_signals == 0 && *backward_signals == 0 {
                match (*sim_layer, *verdict) {
                    (4, SimVerdict::Block) => (0, 1),
                    (1, SimVerdict::Checkpoint) => (1, 0),
                    _ => (0, 0),
                }
            } else {
                (*forward_signals, *backward_signals)
            }
        }
        _ => (0, 0),
    }
}

fn payload_for(event: &TraceEvent) -> String {
    if let TraceEvent::ToolResultReceived {
        call_id,
        tool_name,
        trl_stage_reached,
        success,
        output,
        error,
        esce_layer,
        duration_ms,
        cache_hit,
    } = event
    {
        let full = canonical_json(output);
        let size = full.len();
        return serde_json::json!({
            "call_id": call_id.to_string(),
            "tool_name": tool_name,
            "trl_stage_reached": trl_stage_reached,
            "success": success,
            "error": error,
            "esce_layer": esce_layer.map(|l| l.to_string()),
            "duration_ms": duration_ms,
            "cache_hit": cache_hit,
            "output_truncated": size > MAX_TOOL_OUTPUT_BYTES,
            "output_size_bytes": size,
        })
        .to_string();
    }
    serde_json::to_string(event).unwrap_or_else(|_| "{}".to_string())
}

/// Deterministic JSON with object keys sorted at every depth.
pub fn canonical_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_default(),
                        canonical_json(&map[key])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        serde_json::Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", parts.join(","))
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}
