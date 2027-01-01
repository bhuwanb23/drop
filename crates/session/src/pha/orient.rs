//! ORIENT executor logic (sub-phase 3.4): tool-output accumulation,
//! context hints, TaskPlan quality scoring/validation, the
//! anti-premature-transition guard, and the transition decision.
//! The session loop (`loop.rs`) owns turn driving; this module is
//! the phase-specific brain it calls at the three executor points
//! (before the request via hints, after the response via
//! extraction inputs, at the transition check via `decide`).

use std::sync::Arc;

use rusqlite::Connection;

use agent_core::trace::TraceEvent;
use agent_core::types::{ExtractionStrategy, Phase, TaskComplexity};

use super::accumulate::accumulate_orient;
use super::extract::{extract_task_plan, quality_score, validate_plan};
use super::plan_store::compute_dfpep;
use super::state::{OrientPhaseState, PhaseStateMachine, TransitionReason};
use super::transitions::execute_transition;
use super::SessionLoopParams;
use crate::ollama::llm::{ChatMessage, LLMClient};
use tools::ToolContext;

use crate::toolcall::{run_turn, Dispatcher};

/// Acceptance threshold for the averaged quality score.
pub const QUALITY_THRESHOLD: f32 = 0.6;

// ─── Context hints ────────────────────────────────────────────────

/// Per-turn hints fed to the context assembler (guide Point A).
pub struct OrientContextHints {
    pub search_guidance: Option<String>,
    pub accumulated_entities: Vec<String>,
    pub unresolved_questions: Vec<String>,
    pub turn_number: u8,
    pub is_final_turn: bool,
}

/// The `{ACCUMULATED_ENTITIES_SECTION}` fill: empty on turn 1,
/// a "Previously found:" bullet list afterwards (cap 20 names).
pub fn accumulated_section(state: &OrientPhaseState) -> String {
    if state.found_entities.is_empty() {
        return String::new();
    }
    let mut section = String::from("Previously found:");
    for entity in state.found_entities.iter().take(20) {
        section.push_str(&format!("\n- {}", entity.qualified_name));
    }
    section
}

fn queries_overlap(a: &str, b: &str) -> bool {
    let words = |s: &str| {
        s.split_whitespace()
            .filter(|w| w.len() > 3)
            .map(ToString::to_string)
            .collect::<Vec<String>>()
    };
    let (wa, wb) = (words(a), words(b));
    wa.iter().any(|w| wb.contains(w))
}

/// Compute this turn's hints from the accumulated state.
pub fn compute_hints(
    state: &OrientPhaseState,
    turn_number: u8,
    orient_max: u8,
) -> OrientContextHints {
    let is_final_turn = turn_number >= orient_max;
    let guidance = if is_final_turn {
        Some(
            "FINAL TURN. Output the TaskPlan JSON now. Use the entities you have found. \
             Do not make additional tool calls unless essential. After producing the \
             TaskPlan, stop."
                .to_string(),
        )
    } else if turn_number <= 1 {
        Some("Start by searching for the entities mentioned in the task.".to_string())
    } else if state.found_entities.len() >= 3 {
        let first: Vec<&str> = state
            .found_entities
            .iter()
            .take(3)
            .map(|e| e.qualified_name.as_str())
            .collect();
        Some(format!(
            "Found: {}. Continue investigating dependencies and test coverage.",
            first.join(", ")
        ))
    } else if state.search_queries_made.len() >= 2 {
        let last = state.search_queries_made.last().map_or("", String::as_str);
        let repeated = state.search_queries_made[..state.search_queries_made.len() - 1]
            .iter()
            .any(|q| queries_overlap(q, last));
        if repeated {
            Some(format!(
                "You have already searched for '{last}'. Try a different angle: \
                 search for callers or look at test coverage."
            ))
        } else {
            Some(
                "Continue investigating: check callers, dependencies, and test coverage \
                 for the entities found so far."
                    .to_string(),
            )
        }
    } else {
        Some(
            "Continue investigating: check callers, dependencies, and test coverage \
             for the entities found so far."
                .to_string(),
        )
    };
    OrientContextHints {
        search_guidance: guidance,
        accumulated_entities: state
            .found_entities
            .iter()
            .map(|e| e.qualified_name.clone())
            .collect(),
        unresolved_questions: Vec::new(),
        turn_number,
        is_final_turn,
    }
}

// ─── Guard + decision ─────────────────────────────────────────────

/// Keyword-based complexity estimate from the raw task text.
pub fn preliminary_complexity(task: &str) -> TaskComplexity {
    let lower = task.to_ascii_lowercase();
    const COMPLEX: [&str; 4] = ["architecture", "migration", "api change", "redesign"];
    const MODERATE: [&str; 5] = ["refactor", "rename", "multiple files", "several", "across"];
    if COMPLEX.iter().any(|w| lower.contains(w)) {
        TaskComplexity::Complex
    } else if MODERATE.iter().any(|w| lower.contains(w)) {
        TaskComplexity::Moderate
    } else {
        TaskComplexity::Simple
    }
}

/// Minimum ORIENT tool calls before a transition may fire.
/// Simple tasks are exempt (0) — see the 3.4 record reconciliations.
pub fn min_tool_calls_for(complexity: TaskComplexity) -> u32 {
    match complexity {
        TaskComplexity::Simple => 0,
        TaskComplexity::Moderate => 3,
        TaskComplexity::Complex => 5,
    }
}

/// Completion-language scan over the model's final text.
pub fn has_completion_language(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const PHRASES: [&str; 5] = [
        "identified all the relevant entities",
        "identified all relevant entities",
        "analysis complete",
        "complete analysis",
        "ready to proceed to planning",
    ];
    PHRASES.iter().any(|p| lower.contains(p))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionDecision {
    Continue,
    Transition { forced: bool },
}

pub struct DecideInput {
    pub quality: f32,
    pub has_plan: bool,
    pub is_final_turn: bool,
    pub preliminary: TaskComplexity,
    pub completion_language: bool,
    pub new_violation: bool,
}

/// The transition check (guide Point C).
pub fn decide(state: &OrientPhaseState, input: &DecideInput) -> TransitionDecision {
    if input.is_final_turn {
        return TransitionDecision::Transition { forced: true };
    }
    if !input.has_plan {
        return TransitionDecision::Continue;
    }
    // Out-of-scope signal (Condition 4/T11 reconciliation): a plan
    // extracted on a turn after the first violation is accepted
    // without re-checking quality or the guard.
    if state.violation_count > 0 && !input.new_violation {
        return TransitionDecision::Transition { forced: false };
    }
    let guard_ok = state.total_tool_calls >= min_tool_calls_for(input.preliminary)
        || input.completion_language;
    if input.quality > QUALITY_THRESHOLD && guard_ok {
        TransitionDecision::Transition { forced: false }
    } else {
        TransitionDecision::Continue
    }
}

// ─── Turn driver (split out of loop.rs for the ≤400-line rule) ─────

/// Executes one ORIENT turn: trace start → model/tools → accumulate
/// → extract/validate/score → trace attempt → best-candidate →
/// decide. Returns true when the turn failed (transport error or
/// the PLAN transition errored), matching the loop's `turn_failed`.
#[allow(clippy::too_many_arguments)]
pub async fn run_orient_turn(
    state: &mut PhaseStateMachine,
    conn: &Connection,
    client: &Arc<LLMClient>,
    dispatcher: &Dispatcher,
    tool_ctx: &ToolContext,
    assembled: &mut Vec<ChatMessage>,
    scan_start: usize,
    history: &mut Vec<ChatMessage>,
    phase: Phase,
    turn_number: u32,
    params: &SessionLoopParams,
    plan_dfpep: &mut Option<String>,
) -> bool {
    let _ = state.tracer.record(TraceEvent::OrientTurnStarted {
        turn_number: u32::from(state.turn_counters.turns_for(Phase::Orient)),
        is_final_turn: state.at_turn_limit(),
        accumulated_entity_count: u32::try_from(state.orient_state.found_entities.len())
            .unwrap_or(u32::MAX),
    });
    match run_turn(
        client,
        dispatcher,
        tool_ctx,
        assembled,
        phase,
        turn_number,
        params.max_rounds,
        params.max_content_chars,
        None,
    )
    .await
    {
        Ok(outcome) => {
            let new_messages: Vec<ChatMessage> = assembled[scan_start..].to_vec();
            let new_violation = accumulate_orient(&mut state.orient_state, &new_messages);
            *history = assembled[2..].to_vec();
            let mut extracted = extract_task_plan(
                &outcome.text,
                state.session_id,
                state.task_description(),
                conn,
            );
            validate_plan(conn, &mut extracted.plan);
            let quality = quality_score(conn, &extracted.plan, extracted.strategy);
            let succeeded = matches!(
                extracted.strategy,
                ExtractionStrategy::JsonBlock | ExtractionStrategy::InlineJson
            );
            let _ = state.tracer.record(TraceEvent::OrientExtractionAttempted {
                strategy: Some(extracted.strategy),
                succeeded,
                quality_score: Some(quality),
            });
            let replace = match &state.orient_state.task_plan {
                None => true,
                Some(existing) => {
                    quality >= quality_score(conn, existing, existing.extraction_strategy)
                }
            };
            if replace {
                state.orient_state.task_plan = Some(extracted.plan.clone());
            }
            let decision = decide(
                &state.orient_state,
                &DecideInput {
                    quality,
                    has_plan: true,
                    is_final_turn: state.at_turn_limit(),
                    preliminary: preliminary_complexity(state.task_description()),
                    completion_language: has_completion_language(&outcome.text),
                    new_violation,
                },
            );
            match decision {
                TransitionDecision::Continue => {
                    let guidance = if new_violation {
                        "edit_file and task_complete are not available in ORIENT. \
                         Continue read-only analysis with the available tools."
                    } else if state.orient_state.total_tool_calls == 0 {
                        "You need to use the available tools to find the relevant \
                         code. Start with search_code."
                    } else if quality <= QUALITY_THRESHOLD {
                        "The TaskPlan needs more evidence. Keep investigating with \
                         the tools, then output an improved TaskPlan JSON."
                    } else {
                        "You have not investigated enough yet for a task of this \
                         complexity. Make more tool calls, then output the \
                         TaskPlan JSON."
                    };
                    history.push(ChatMessage::user(format!(
                        "{guidance} When ready, output the TaskPlan as a JSON code \
                         block with target_entities, dependency_entities, \
                         test_coverage, risk_flags, and estimated_complexity."
                    )));
                    false
                }
                TransitionDecision::Transition { forced } => {
                    if !state.orient_state.schema_tables_seen.is_empty() {
                        if let Some(plan) = &mut state.orient_state.task_plan {
                            plan.has_database_changes = true;
                        }
                    }
                    let completed = state
                        .orient_state
                        .task_plan
                        .clone()
                        .unwrap_or(extracted.plan);
                    let completed_strategy = completed.extraction_strategy;
                    let _ = state.tracer.record(TraceEvent::OrientComplete {
                        task_plan: completed,
                        extraction_strategy: completed_strategy,
                        quality_score: quality,
                        turns_used: u32::from(state.turn_counters.turns_for(Phase::Orient)),
                        total_tool_calls: state.orient_state.total_tool_calls,
                        forced_completion: forced,
                    });
                    *plan_dfpep = compute_dfpep(state, conn, params);
                    execute_transition(
                        state,
                        Phase::Plan,
                        TransitionReason::NaturalCompletion,
                        conn,
                    )
                    .is_err()
                }
            }
        }
        Err(_error) => true,
    }
}
