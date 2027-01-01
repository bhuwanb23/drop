//! Pure formatting from a `TraceEvent` to one human-readable log entry.

use crate::types::{Severity, TestStatus};

use super::event::{EilAction, ModelResponseType, PhaseTransitionReason, SimVerdict, TraceEvent};
use super::format_helpers::{
    budget_log, checkpoint_log, compaction_log, esce_log, git_log, impossibility_log,
    ollama_health_log, params_summary, result_summary, scsg_log, session_ended_log,
    session_started_log, tier_assignment_log, truncate_chars, user_override_log,
};
use super::log::LogTag;

#[derive(Debug, Clone)]
pub struct FormattedLog {
    pub tag: LogTag,
    pub message: String,
    pub full_content: Option<String>,
    pub severity: Severity,
    pub verbose_only: bool,
}

pub fn format_log(event: &TraceEvent) -> FormattedLog {
    match event {
        TraceEvent::ToolCalled {
            tool_name,
            parameters,
            ..
        } => {
            let summary = params_summary(tool_name, parameters);
            FormattedLog {
                tag: LogTag::Tool,
                message: format!("{tool_name} {summary}").trim_end().to_string(),
                full_content: Some(format!(
                    "params: {}",
                    serde_json::to_string(parameters).unwrap_or_default()
                )),
                severity: Severity::Info,
                verbose_only: false,
            }
        }
        TraceEvent::ToolResultReceived {
            tool_name,
            success,
            output,
            error,
            cache_hit,
            trl_stage_reached,
            ..
        } => {
            let message = if *success {
                result_summary(tool_name, output)
            } else {
                let reason = error.clone().unwrap_or_else(|| "tool returned an error".into());
                format!("{tool_name} failed: {}", truncate_chars(&reason, 80))
            };
            let mut full = format!(
                "stage {} {}",
                trl_stage_reached,
                if *cache_hit { "(cache hit)" } else { "(executed)" }
            );
            if let Some(err) = error {
                full.push_str(&format!(" error={err}"));
            }
            FormattedLog {
                tag: if *success { LogTag::Result } else { LogTag::Fail },
                message,
                full_content: Some(full),
                severity: if *success {
                    Severity::Info
                } else {
                    Severity::Warning
                },
                verbose_only: *cache_hit && *success,
            }
        }
        TraceEvent::ModelResponseReceived {
            tier,
            tokens_total,
            response_type,
            tool_call_count,
            duration_ms,
            finish_reason,
            ..
        } => {
            if finish_reason == "length" {
                FormattedLog {
                    tag: LogTag::Warn,
                    message: "Model truncated — increase context window or reduce input.".into(),
                    full_content: Some(format!(
                        "tier {tier}, {tokens_total} tokens, finish_reason=length"
                    )),
                    severity: Severity::Warning,
                    verbose_only: false,
                }
            } else {
                let mut message =
                    format!("Model response: {tokens_total} tokens ({response_type}), {duration_ms}ms");
                if *response_type == ModelResponseType::ToolCall
                    || *response_type == ModelResponseType::ToolCallWithText
                {
                    message.push_str(&format!(
                        " — {} tool call{}",
                        tool_call_count,
                        if *tool_call_count == 1 { "" } else { "s" }
                    ));
                }
                FormattedLog {
                    tag: LogTag::Info,
                    message,
                    full_content: Some(format!("tier {tier}, finish_reason={finish_reason}")),
                    severity: Severity::Info,
                    verbose_only: false,
                }
            }
        }
        TraceEvent::ModelCallStarted {
            model_name,
            phase,
            tool_count,
            message_count,
            temperature,
            max_tokens,
            ..
        } => FormattedLog {
            tag: LogTag::Info,
            message: format!("model call → {model_name} ({phase:?}, {tool_count} tools)"),
            full_content: Some(format!(
                "{message_count} messages, temperature={temperature}, max_tokens={max_tokens:?}"
            )),
            severity: Severity::Info,
            verbose_only: true,
        },
        TraceEvent::ModelCallCompleted {
            done_reason,
            total_tokens,
            stream_duration_ms,
            retry_count,
            tool_calls_requested,
            ..
        } => {
            let degraded = done_reason == "error" || *retry_count > 0;
            let mut message = format!(
                "model call completed: {total_tokens} tokens in {stream_duration_ms}ms ({done_reason})"
            );
            if *retry_count > 0 {
                message.push_str(&format!(" after {retry_count} retries"));
            }
            if *tool_calls_requested > 0 {
                message.push_str(&format!(" — {tool_calls_requested} tool calls"));
            }
            FormattedLog {
                tag: if degraded {
                    LogTag::Warn
                } else {
                    LogTag::Info
                },
                message,
                full_content: None,
                severity: if degraded {
                    Severity::Warning
                } else {
                    Severity::Info
                },
                verbose_only: !degraded,
            }
        }
        TraceEvent::SimCheckRan {
            sim_layer,
            check_name,
            verdict,
            evidence,
            action_taken,
            pevg_score,
            ..
        } => {
            let mut message = format!("SIM Layer {sim_layer}: {check_name} — {verdict}");
            if let Some(evidence) = evidence {
                message.push_str(&format!(": {evidence}"));
            }
            let full = action_taken
                .as_ref()
                .map(|a| format!("action={a}, pevg={pevg_score:.2}"));
            FormattedLog {
                tag: if *verdict == SimVerdict::Block {
                    LogTag::Warn
                } else {
                    LogTag::Sim
                },
                message,
                full_content: full,
                severity: match verdict {
                    SimVerdict::Block => Severity::Blocker,
                    SimVerdict::Warn => Severity::Warning,
                    SimVerdict::Pass | SimVerdict::Checkpoint => Severity::Info,
                },
                verbose_only: *verdict == SimVerdict::Pass,
            }
        }
        TraceEvent::SimRunCompleted {
            layer_results,
            overall,
            total_duration_ms,
            budget_exceeded,
            context_modifications_count,
            ..
        } => {
            let passes = layer_results.iter().filter(|l| l.verdict == "PASS").count();
            let mut message = format!(
                "SIM run: {overall} — {passes}/{} pass in {total_duration_ms}ms",
                layer_results.len()
            );
            if *context_modifications_count > 0 {
                message.push_str(&format!(" · {} modification(s)", context_modifications_count));
            }
            if *budget_exceeded {
                message.push_str(" · budget exceeded");
            }
            FormattedLog {
                tag: if *budget_exceeded {
                    LogTag::Warn
                } else {
                    LogTag::Sim
                },
                message,
                full_content: Some(format!(
                    "overall={overall}, budget_exceeded={budget_exceeded}, \
                     modifications={context_modifications_count}, layers={passes}/{}",
                    layer_results.len()
                )),
                severity: if *budget_exceeded || overall == "BlockThisTurn" {
                    Severity::Warning
                } else {
                    Severity::Info
                },
                verbose_only: overall == "Proceed" && !*budget_exceeded,
            }
        }
        TraceEvent::ModelTierEscalation {
            from_tier,
            to_tier,
            attribution,
            pevg_at_escalation,
            retry_count_this_node,
            retry_count_this_session,
            ..
        } => FormattedLog {
            tag: LogTag::Sim,
            message: format!(
                "Layer 2: {attribution} failure — escalating Tier {from_tier} → Tier {to_tier} \
                 (retry {retry_count_this_node} this node, {retry_count_this_session} this session)"
            ),
            full_content: Some(format!(
                "pevg_at_escalation={pevg_at_escalation:.2}, \
                 retry_count_this_node={retry_count_this_node}, \
                 retry_count_this_session={retry_count_this_session}"
            )),
            severity: Severity::Warning,
            verbose_only: false,
        },
        TraceEvent::ContextTrimmed {
            messages_removed,
            drift_consecutive_turns,
            reason,
            ..
        } => FormattedLog {
            tag: LogTag::Sim,
            message: format!(
                "Layer 3: history trimmed ({messages_removed} messages, drift turn \
                 {drift_consecutive_turns})"
            ),
            full_content: Some(format!(
                "messages_removed={messages_removed}, \
                 drift_consecutive_turns={drift_consecutive_turns}, reason={reason}"
            )),
            severity: Severity::Warning,
            verbose_only: false,
        },
        TraceEvent::EilFinding {
            eil_stage,
            description,
            severity,
            action_taken,
            correction_detail,
            ..
        } => {
            let mut message = format!("EIL Stage {eil_stage}: {description}");
            if *action_taken == EilAction::Blocked {
                message = format!("EIL Stage {eil_stage}: edit blocked — {description}");
            }
            FormattedLog {
                tag: match severity {
                    Severity::Blocker => LogTag::Error,
                    Severity::Warning => LogTag::Eil,
                    Severity::Info => LogTag::Info,
                },
                message,
                full_content: correction_detail.clone(),
                severity: *severity,
                verbose_only: false,
            }
        }
        TraceEvent::BardClassification {
            test_id,
            classification,
            current_status,
            ..
        } => FormattedLog {
            tag: LogTag::Bard,
            message: format!("{test_id}: {classification} ({})", status_label(current_status)),
            full_content: None,
            severity: if *classification == crate::types::FailureClass::NewFailure {
                Severity::Blocker
            } else {
                Severity::Warning
            },
            verbose_only: false,
        },
        TraceEvent::TigVerdict {
            test_file,
            verdict,
            nqd_score,
            ..
        } => {
            let blocked = *verdict == crate::types::TigOverallVerdict::Blocked;
            FormattedLog {
                tag: if blocked { LogTag::Error } else { LogTag::Eil },
                message: format!(
                    "TIG: {} — {verdict} (NQD {nqd_score})",
                    test_file.display()
                ),
                full_content: None,
                severity: if blocked {
                    Severity::Blocker
                } else {
                    Severity::Warning
                },
                verbose_only: false,
            }
        }
        TraceEvent::EosbEvent {
            trigger_type,
            rerun_result,
            override_accepted,
            ..
        } => FormattedLog {
            tag: LogTag::Warn,
            message: format!(
                "EOSB: {trigger_type} — re-run {rerun_result}, override accepted: {override_accepted}"
            ),
            full_content: None,
            severity: Severity::Warning,
            verbose_only: false,
        },
        TraceEvent::BudgetStateChanged { .. } => budget_log(event),
        TraceEvent::CircuitBreakerFired {
            error_type,
            consecutive_count,
            trip_level,
            ..
        } => FormattedLog {
            tag: LogTag::Error,
            message: format!(
                "Circuit breaker: {consecutive_count} consecutive {error_type} — {trip_level}"
            ),
            full_content: None,
            severity: Severity::Blocker,
            verbose_only: false,
        },
        TraceEvent::PhaseTransition {
            from_phase,
            to_phase,
            reason,
            output_summary,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: phase_message(*from_phase, *to_phase, *reason, output_summary),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::OrientTurnStarted {
            turn_number,
            is_final_turn,
            accumulated_entity_count,
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "ORIENT turn {turn_number} started ({accumulated_entity_count} entities accumulated){}",
                if *is_final_turn { " — final turn" } else { "" }
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::OrientExtractionAttempted {
            strategy,
            succeeded,
            quality_score,
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "ORIENT extraction: strategy={strategy:?} succeeded={succeeded} quality={quality_score:?}"
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::OrientComplete {
            task_plan,
            forced_completion,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "ORIENT complete — {} target(s), {:?} complexity{}",
                task_plan.target_entities.len(),
                task_plan.estimated_complexity,
                if *forced_completion { " (forced)" } else { "" }
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::PlanStepStarted {
            step,
            turn_number,
            tokens_so_far,
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "PLAN step {step} started (turn {turn_number}, {tokens_so_far} tokens so far)"
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::PlanAConstraintsExtracted {
            constraint_count,
            constraint_types,
            tokens_used,
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "PLAN-A: {constraint_count} constraint(s) extracted [{}] ({tokens_used} tokens)",
                constraint_types.join(", ")
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::PlanBValidationResult {
            passed,
            violation_count,
            approved_entity_count,
            tokens_used,
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "PLAN-B: {} ({violation_count} violation(s), {approved_entity_count} approved entities, {tokens_used} tokens)",
                if *passed { "approach valid" } else { "violations found" }
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::PlanCStructuredOutputResult {
            success,
            correction_attempts,
            extraction_used,
            node_count,
            edge_count,
            tokens_used,
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "PLAN-C: {} ({node_count} nodes, {edge_count} edges, {correction_attempts} corrections, extraction={extraction_used}, {tokens_used} tokens)",
                if *success {
                    "ValidatedEditPlan accepted"
                } else {
                    "structured output failed"
                }
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::PlanComplete {
            complexity,
            node_count,
            parallel_group_count,
            multi_agent_viable,
            total_turns,
            total_tokens,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "PLAN complete — {node_count} nodes, {parallel_group_count} parallel group(s), {complexity:?}, viable={multi_agent_viable} ({total_turns} turns, {total_tokens} tokens)"
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::ExecuteTurnStarted {
            node_index,
            node_qualified_name,
            completed_nodes_count,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "EXECUTE node {} — {node_qualified_name} ({completed_nodes_count} done)",
                node_index + 1
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: true,
        },
        TraceEvent::NodeCompletionDetected {
            node_qualified_name,
            tests_passed,
            nodes_total,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "\u{2713} Node complete — {node_qualified_name} ({tests_passed} tests passing, {nodes_total} total)"
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::NodeAdvanced {
            to_node_id,
            remaining_nodes,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "EXECUTE advanced to node {to_node_id} ({remaining_nodes} remaining)"
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: true,
        },
        TraceEvent::Checkpoint {
            checkpoint_number,
            description,
            trigger_reason,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!("Checkpoint {checkpoint_number}: {description}"),
            full_content: None,
            severity: if trigger_reason == "PRE_RISKY_ACTION" {
                Severity::Warning
            } else {
                Severity::Info
            },
            // Routine interval checkpoints are verbose-only (4.3);
            // spikes, first-pass and pre-risky are always visible.
            verbose_only: matches!(
                trigger_reason.as_str(),
                "INTERVAL_REACHED" | "interval"
            ),
        },
        TraceEvent::ExecuteComplete {
            transition_reason,
            nodes_completed,
            nodes_total,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "EXECUTE complete — {nodes_completed}/{nodes_total} nodes ({transition_reason})"
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::VerifyTurnStarted {
            turn_number,
            re_entry_number,
            ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!("VERIFY turn {turn_number} (re-entry {re_entry_number})"),
            full_content: None,
            severity: Severity::Info,
            verbose_only: true,
        },
        TraceEvent::DdeCheckCompleted {
            entity_edited,
            caller_updated,
            tests_pass,
            lint_pass,
            all_nodes_complete,
            overall_verdict,
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!(
                "DDE {overall_verdict} \u{2014} ENTITY_EDITED {entity_edited}, CALLER_UPDATED {caller_updated}, TESTS_PASS {tests_pass}, LINT_PASS {lint_pass}, ALL_NODES_COMPLETE {all_nodes_complete}"
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::TaskCompleteAccepted { summary, .. } => FormattedLog {
            tag: LogTag::Phase,
            message: format!("\u{2713} Task complete accepted \u{2014} {}", truncate_chars(summary, 80)),
            full_content: None,
            severity: Severity::Info,
            verbose_only: false,
        },
        TraceEvent::TaskCompleteRejected {
            failing_criteria, ..
        } => FormattedLog {
            tag: LogTag::Phase,
            message: format!("task_complete rejected: {}", failing_criteria.join(", ")),
            full_content: None,
            severity: Severity::Warning,
            verbose_only: false,
        },
        TraceEvent::CompactionRan { .. } => compaction_log(event),
        TraceEvent::CheckpointSaved { .. } => checkpoint_log(event),
        TraceEvent::ImpossibilityDeclared { .. } => impossibility_log(event),
        TraceEvent::SessionStarted { .. } => session_started_log(event),
        TraceEvent::SessionEnded { .. } => session_ended_log(event),
        TraceEvent::UserOverrideRecorded { .. } => user_override_log(event),
        TraceEvent::EsceClassified { .. } => esce_log(event),
        TraceEvent::GitOperationPerformed { .. } => git_log(event),
        TraceEvent::ScsgAuditCompleted { .. } => scsg_log(event),
        TraceEvent::OllamaHealthCheck { .. } => ollama_health_log(event),
        TraceEvent::TurnStarted {
            phase,
            turn_number,
            phase_turn,
        } => FormattedLog {
            tag: LogTag::Info,
            message: format!("{phase:?} turn {turn_number} started (phase turn {phase_turn})"),
            full_content: None,
            severity: Severity::Info,
            verbose_only: true,
        },
        TraceEvent::TierAssignment { .. } => tier_assignment_log(event),
        TraceEvent::PlanCorrectionAttempt {
            attempt,
            previous_error_count,
            new_error_count,
            ..
        } => FormattedLog {
            tag: LogTag::Warn,
            message: format!(
                "PLAN: schema error — correcting (attempt {attempt}, errors {previous_error_count} → {new_error_count})"
            ),
            full_content: None,
            severity: Severity::Warning,
            verbose_only: false,
        },
        TraceEvent::PlanPhaseCompleted {
            passed,
            correction_attempts,
            extraction_used,
            node_count,
            complexity,
            ..
        } => FormattedLog {
            tag: LogTag::Info,
            message: format!(
                "PLAN: {} ({} nodes, {:?}, corrections={correction_attempts}, extraction={extraction_used})",
                if *passed {
                    "ValidatedEditPlan accepted"
                } else {
                    "ValidatedEditPlan rejected"
                },
                node_count,
                complexity,
            ),
            full_content: None,
            severity: if *passed {
                Severity::Info
            } else {
                Severity::Warning
            },
            verbose_only: false,
        },
        TraceEvent::EmbeddingBatchCompleted {
            batch_size,
            model_name,
            prompt_tokens,
            duration_ms,
            entities_per_second,
        } => FormattedLog {
            tag: LogTag::Info,
            message: format!(
                "Embeddings: {batch_size} entities via {model_name} ({prompt_tokens} tokens, {entities_per_second:.0}/s, {duration_ms}ms)"
            ),
            full_content: None,
            severity: Severity::Info,
            verbose_only: true,
        },
    }
}

fn phase_message(
    from: crate::types::Phase,
    to: crate::types::Phase,
    reason: PhaseTransitionReason,
    summary: &str,
) -> String {
    let head = match reason {
        PhaseTransitionReason::NaturalCompletion => format!("{from} complete"),
        PhaseTransitionReason::TurnLimitReached => format!("{from} turn limit reached"),
        PhaseTransitionReason::BudgetPressure => format!("{from} stopped — budget pressure"),
        PhaseTransitionReason::ValidationFailed => format!("{from} validation failed"),
        PhaseTransitionReason::UserInterruption => format!("{from} interrupted by user"),
    };
    if summary.trim().is_empty() {
        format!("{head} → {to}")
    } else {
        format!("{head} — {summary} (→ {to})")
    }
}

fn status_label(status: &TestStatus) -> &'static str {
    match status {
        TestStatus::Pass => "PASS",
        TestStatus::Fail { .. } => "FAIL",
        TestStatus::Skip { .. } => "SKIP",
        TestStatus::Error { .. } => "ERROR",
    }
}
