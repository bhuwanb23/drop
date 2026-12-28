//! PLAN-A/B/C step runners (sub-phase 3.5): constraint
//! extraction, approach validation, and the structured
//! ValidatedEditPlan call, driven step-per-turn by the main
//! loop (see the step-machine reconciliation in the 3.5 record).
//! Each step emits its trace events and accounts tokens into
//! `PlanPhaseState`; PLAN-B is advisory and never blocks PLAN-C.

use std::sync::Arc;

use agent_core::prompts::{PLAN_A_STEP, PLAN_B_STEP, PLAN_COMBINED_STEP, PLAN_C_STEP};
use agent_core::trace::TraceEvent;
use agent_core::types::{
    derived_schema, AgentError, ConstraintDocument, Phase, PlanAOutput, PlanBOutput, TaskPlan,
    ValidatedEditPlan, ValidationResult,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::state::PhaseStateMachine;
use crate::ollama::llm::{ChatMessage, LLMClient, ModelRequest};
use crate::structured_output::call::{
    call_complete_structured, call_complete_structured_generic, StructuredCallOptions,
};
use crate::structured_output::prompt::NoFewShotPolicy;
use crate::structured_output::validate::{NoopQualifiedNameChecker, ValidationReport};

static NO_FEW_SHOT: NoFewShotPolicy = NoFewShotPolicy;
static NOOP_CHECKER: NoopQualifiedNameChecker = NoopQualifiedNameChecker;

fn opts(max_corrections: u32) -> StructuredCallOptions<'static> {
    StructuredCallOptions {
        max_corrections,
        few_shot: &NO_FEW_SHOT,
        name_checker: &NOOP_CHECKER,
    }
}

/// Generic deserialize-only validation for PLAN-A/B schemas
/// (server-side `format` enforcement does the heavy lifting).
fn validate_deserialize<T: DeserializeOwned>(value: &Value) -> (ValidationReport, Option<Value>) {
    let report = |passed: bool, semantic: Vec<String>| ValidationReport {
        passed,
        schema_errors: Vec::new(),
        referential_errors: Vec::new(),
        semantic_errors: semantic,
        semantic_warnings: Vec::new(),
        auto_corrections_applied: Vec::new(),
    };
    match serde_json::from_value::<T>(value.clone()) {
        Ok(_) => (report(true, Vec::new()), Some(value.clone())),
        Err(err) => (
            report(
                false,
                vec![format!("response does not match required schema: {err}")],
            ),
            None,
        ),
    }
}

/// Extraction fallback: deserialize the outermost JSON object.
fn extract_json<T: DeserializeOwned>(raw: &str) -> Option<T> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    serde_json::from_str(&raw[start..=end]).ok()
}

fn account_tokens(state: &mut PhaseStateMachine, tokens: u32, corrections: u32) {
    state.record_tokens(Phase::Plan, tokens);
    state.plan_state.plan_tokens_total = state.plan_state.plan_tokens_total.saturating_add(tokens);
    state.plan_state.correction_attempts = corrections;
}

fn emit_step_started(state: &mut PhaseStateMachine, step: u8) {
    let _ = state.tracer.record(TraceEvent::PlanStepStarted {
        step,
        turn_number: state.turn_counters.turns_for(Phase::Plan),
        tokens_so_far: state.plan_state.plan_tokens_total,
    });
}

/// DFPEP entity list for PLAN-B input: dependency_set in
/// topological order, falling back to TaskPlan targets+deps.
pub fn dfpep_entity_list(plan_dfpep: Option<&str>, task_plan: &TaskPlan) -> Vec<String> {
    if let Some(json_text) = plan_dfpep {
        if let Ok(value) = serde_json::from_str::<Value>(json_text) {
            let mut out: Vec<String> = Vec::new();
            if let Some(deps) = value.pointer("/dependency_set").and_then(Value::as_array) {
                for dep in deps {
                    if let Some(name) = dep.get("qualified_name").and_then(Value::as_str) {
                        out.push(name.to_string());
                    }
                }
            }
            if out.is_empty() {
                if let Some(primary) = value.pointer("/primary_entities").and_then(Value::as_array)
                {
                    for entity in primary {
                        if let Some(name) = entity.as_str() {
                            out.push(name.to_string());
                        }
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }
    let mut out = task_plan.target_entities.clone();
    for dep in &task_plan.dependency_entities {
        if !out.contains(dep) {
            out.push(dep.clone());
        }
    }
    out
}

/// ≤5-line human summary of the constraint document for PLAN-C
/// and EXECUTE context injection.
pub fn constraint_summary(document: &ConstraintDocument) -> String {
    if document.constraints.is_empty() {
        return "(no constraints extracted)".to_string();
    }
    document
        .constraints
        .iter()
        .take(5)
        .map(|c| format!("- [{:?}] {}", c.category, c.description))
        .collect::<Vec<_>>()
        .join("\n")
}

fn dedupe_merge(primary: &[String], extra: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in primary.iter().chain(extra.iter()) {
        if !out.contains(name) {
            out.push(name.clone());
        }
    }
    out
}

/// PLAN-A: extract constraints (one structured call, no tools).
/// Failure yields an empty document and PLAN-B proceeds.
pub async fn run_plan_a(
    state: &mut PhaseStateMachine,
    client: &Arc<LLMClient>,
    request: ModelRequest,
    max_corrections: u32,
) -> Result<(), AgentError> {
    emit_step_started(state, 1);
    let response = call_complete_structured_generic::<PlanAOutput>(
        client,
        request,
        &opts(max_corrections),
        derived_schema::<PlanAOutput>(),
        PLAN_A_STEP.to_string(),
        &validate_deserialize::<PlanAOutput>,
        &extract_json::<PlanAOutput>,
        &|_| None,
    )
    .await?;
    let tokens = response.prompt_tokens + response.completion_tokens;
    account_tokens(state, tokens, response.correction_attempts);
    let document = response
        .value
        .as_ref()
        .map_or_else(ConstraintDocument::empty, ConstraintDocument::from_plan_a);
    let types: Vec<String> = document
        .constraints
        .iter()
        .map(|c| format!("{:?}", c.category))
        .collect();
    state.plan_state.constraint_document = Some(document.clone());
    let _ = state.tracer.record(TraceEvent::PlanAConstraintsExtracted {
        constraint_count: document.constraint_count,
        constraint_types: types,
        tokens_used: tokens,
    });
    Ok(())
}

/// PLAN-B: validate the DFPEP approach against PLAN-A
/// constraints (advisory). Failure falls back to the DFPEP list.
pub async fn run_plan_b(
    state: &mut PhaseStateMachine,
    client: &Arc<LLMClient>,
    mut request: ModelRequest,
    max_corrections: u32,
) -> Result<(), AgentError> {
    emit_step_started(state, 2);
    let document = state
        .plan_state
        .constraint_document
        .clone()
        .unwrap_or_else(ConstraintDocument::empty);
    let doc_json = serde_json::to_string(&document).unwrap_or_else(|_| "{}".to_string());
    request.messages.push(ChatMessage::user(format!(
        "Constraints from Step A:\n{doc_json}"
    )));
    let instructions = PLAN_B_STEP.replace(
        "{DFPEP_ENTITY_LIST}",
        &state.plan_state.dfpep_entity_list.join(", "),
    );
    let response = call_complete_structured_generic::<PlanBOutput>(
        client,
        request,
        &opts(max_corrections),
        derived_schema::<PlanBOutput>(),
        instructions,
        &validate_deserialize::<PlanBOutput>,
        &extract_json::<PlanBOutput>,
        &|_| None,
    )
    .await?;
    let tokens = response.prompt_tokens + response.completion_tokens;
    account_tokens(state, tokens, response.correction_attempts);
    let validation = response.value.as_ref().map_or_else(
        || ValidationResult {
            passed: true,
            violations: Vec::new(),
            approved_entity_list: Vec::new(),
            approval_notes: vec![
                "PLAN-B structured extraction failed; DFPEP entity list used".to_string(),
            ],
        },
        ValidationResult::from_plan_b,
    );
    let merged = dedupe_merge(
        &validation.approved_entity_list,
        &state.plan_state.dfpep_entity_list.clone(),
    );
    let approved_count = u32::try_from(merged.len()).unwrap_or(u32::MAX);
    let violation_count = u32::try_from(validation.violations.len()).unwrap_or(u32::MAX);
    state.plan_state.approved_entity_list = merged;
    state.plan_state.validation_result = Some(validation.clone());
    let _ = state.tracer.record(TraceEvent::PlanBValidationResult {
        passed: validation.passed,
        violation_count,
        approved_entity_count: approved_count,
        tokens_used: tokens,
    });
    Ok(())
}

fn plan_c_message(state: &PhaseStateMachine) -> ChatMessage {
    let summary = state.plan_state.constraint_document.as_ref().map_or_else(
        || "(no constraints extracted)".to_string(),
        constraint_summary,
    );
    ChatMessage::user(
        PLAN_C_STEP
            .replace(
                "{APPROVED_ENTITY_LIST}",
                &state.plan_state.approved_entity_list.join(", "),
            )
            .replace("{CONSTRAINT_SUMMARY}", &summary),
    )
}

fn emit_plan_c_result(
    state: &PhaseStateMachine,
    value: &Option<ValidatedEditPlan>,
    response: &crate::structured_output::call::StructuredResponse<ValidatedEditPlan>,
    tokens: u32,
) {
    let _ = state
        .tracer
        .record(TraceEvent::PlanCStructuredOutputResult {
            success: value.is_some(),
            correction_attempts: response.correction_attempts,
            extraction_used: response.extraction_used,
            node_count: value.as_ref().map_or(0, |plan| {
                u32::try_from(plan.nodes.len()).unwrap_or(u32::MAX)
            }),
            edge_count: value.as_ref().map_or(0, |plan| {
                u32::try_from(plan.edges.len()).unwrap_or(u32::MAX)
            }),
            tokens_used: tokens,
        });
}

/// PLAN-C: the structured ValidatedEditPlan call. Returns the
/// raw model plan on success (TDG building is the caller's job).
pub async fn run_plan_c(
    state: &mut PhaseStateMachine,
    client: &Arc<LLMClient>,
    mut request: ModelRequest,
    max_corrections: u32,
) -> Result<Option<ValidatedEditPlan>, AgentError> {
    emit_step_started(state, 3);
    request.messages.push(plan_c_message(state));
    state.plan_state.structured_attempts += 1;
    let response = call_complete_structured(client, request, &opts(max_corrections)).await?;
    let tokens = response.prompt_tokens + response.completion_tokens;
    account_tokens(state, tokens, response.correction_attempts);
    emit_plan_c_result(state, &response.value, &response, tokens);
    Ok(response.value)
}

/// Simple-task combined A+B+C: one structured call; A/B trace
/// events are emitted synthetically (empty document, passed
/// validation over the DFPEP list) per the guide's T14.
pub async fn run_plan_combined(
    state: &mut PhaseStateMachine,
    client: &Arc<LLMClient>,
    mut request: ModelRequest,
    max_corrections: u32,
) -> Result<Option<ValidatedEditPlan>, AgentError> {
    emit_step_started(state, 1);
    if state.plan_state.approved_entity_list.is_empty() {
        state.plan_state.approved_entity_list = state.plan_state.dfpep_entity_list.clone();
    }
    request
        .messages
        .push(ChatMessage::user(PLAN_COMBINED_STEP.to_string()));
    state.plan_state.structured_attempts += 1;
    let response = call_complete_structured(client, request, &opts(max_corrections)).await?;
    let tokens = response.prompt_tokens + response.completion_tokens;
    account_tokens(state, tokens, response.correction_attempts);
    if state.plan_state.constraint_document.is_none() {
        state.plan_state.constraint_document = Some(ConstraintDocument::empty());
    }
    let _ = state.tracer.record(TraceEvent::PlanAConstraintsExtracted {
        constraint_count: 0,
        constraint_types: Vec::new(),
        tokens_used: 0,
    });
    if state.plan_state.validation_result.is_none() {
        state.plan_state.validation_result = Some(ValidationResult {
            passed: true,
            violations: Vec::new(),
            approved_entity_list: state.plan_state.approved_entity_list.clone(),
            approval_notes: vec![
                "Combined PLAN step (Simple task): implicit validation".to_string()
            ],
        });
    }
    let _ = state.tracer.record(TraceEvent::PlanBValidationResult {
        passed: true,
        violation_count: 0,
        approved_entity_count: u32::try_from(state.plan_state.approved_entity_list.len())
            .unwrap_or(u32::MAX),
        tokens_used: 0,
    });
    emit_plan_c_result(state, &response.value, &response, tokens);
    Ok(response.value)
}
