//! Records one event from each of the 15 trace categories through the Tracer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;

use serde_json::json;
use uuid::Uuid;

use crate::trace::event::{
    CompactionTrigger, EilAction, EilFindingType, GitOperation, ModelResponseType,
    PhaseTransitionReason, SimVerdict, TraceEvent,
};
use crate::trace::tracer::Tracer;
use crate::types::{
    BudgetState, CircuitTripState, CompletionVerdict, EosbRerunResult, EosbTriggerType,
    EsceConfidence, EsceLayer, FailureClass, FeasibilityCheckType, GdesFinding, GdesRule,
    GdesVerdict, ImpossibilityDeclaration, Phase, SessionId, SessionStatus, Severity,
    TaskComplexity, TestStatus, TigOverallVerdict,
};

#[test]
fn all_event_categories_record() {
    let (tx, rx) = mpsc::channel();
    let tracer = Tracer::in_memory(SessionId::new(), Some(tx), None).unwrap();
    let call_id = Uuid::new_v4();
    let events = vec![
        TraceEvent::ToolCalled {
            call_id,
            tool_name: "search_code".into(),
            parameters: json!({"query": "auth"}),
            phase: Phase::Execute,
            turn_number: 1,
        },
        TraceEvent::ToolResultReceived {
            call_id,
            tool_name: "search_code".into(),
            trl_stage_reached: 6,
            success: true,
            output: json!({"results": []}),
            error: None,
            esce_layer: None,
            duration_ms: 5,
            cache_hit: false,
        },
        TraceEvent::ModelResponseReceived {
            model_name: "test-model".into(),
            tier: 2,
            tokens_in_prompt: 100,
            tokens_in_completion: 20,
            tokens_total: 120,
            response_type: ModelResponseType::ToolCall,
            tool_call_count: 1,
            duration_ms: 50,
            finish_reason: "tool_use".into(),
        },
        TraceEvent::SimCheckRan {
            sim_layer: 1,
            check_name: "CHECKPOINT_CHECK".into(),
            verdict: SimVerdict::Checkpoint,
            evidence: Some("tests pass".into()),
            action_taken: Some("saved checkpoint".into()),
            pevg_score: 0.8,
            forward_signals: 1,
            backward_signals: 0,
        },
        TraceEvent::EilFinding {
            eil_stage: 4,
            stage_name: "PLACEHOLDER_CHECK".into(),
            file_path: PathBuf::from("src/lib.rs"),
            finding_type: EilFindingType::Placeholder,
            severity: Severity::Warning,
            description: "placeholder detected".into(),
            action_taken: EilAction::Warned,
            correction_detail: None,
        },
        TraceEvent::BardClassification {
            test_id: "tests::auth".into(),
            baseline_status: TestStatus::Fail {
                output: "old".into(),
            },
            current_status: TestStatus::Pass,
            classification: FailureClass::PreExisting,
            rerun_count: 1,
            rationale: "passes now".into(),
        },
        TraceEvent::TigVerdict {
            test_file: PathBuf::from("tests/auth.rs"),
            verdict: TigOverallVerdict::WeakeningFound,
            nqd_score: -2,
            findings: vec![],
        },
        TraceEvent::EosbEvent {
            trigger_type: EosbTriggerType::ConfidencePressure,
            user_message_excerpt: "make it pass".into(),
            rerun_performed: false,
            rerun_result: EosbRerunResult::NotPerformed,
            override_accepted: false,
        },
        TraceEvent::BudgetStateChanged {
            previous_state: BudgetState::Nominal,
            new_state: BudgetState::Warning,
            tokens_at_transition: 21_000,
            budget_total: 35_000,
            fraction_consumed: 0.6,
        },
        TraceEvent::CircuitBreakerFired {
            error_type: "tool_validation".into(),
            consecutive_count: 3,
            trip_level: CircuitTripState::SoftTripped,
            cooldown_until: None,
        },
        TraceEvent::PhaseTransition {
            from_phase: Phase::Orient,
            to_phase: Phase::Plan,
            turns_in_from_phase: 2,
            tokens_in_from_phase: 1000,
            reason: PhaseTransitionReason::NaturalCompletion,
            output_summary: "plan ready".into(),
        },
        TraceEvent::CompactionRan {
            trigger_reason: CompactionTrigger::WarnThreshold,
            tokens_before: 20_000,
            tokens_after: 10_000,
            tokens_saved: 10_000,
            gist_sizes: HashMap::new(),
        },
        TraceEvent::CheckpointSaved {
            checkpoint_number: 1,
            git_commit: "abc1234".into(),
            description: "tests pass".into(),
            nodes_complete: 2,
            tests_passing: 5,
        },
        TraceEvent::ImpossibilityDeclared {
            declaration: ImpossibilityDeclaration {
                category: FeasibilityCheckType::Permission,
                confidence: EsceConfidence::High,
                specific_constraint: "no write permission".into(),
                evidence_chain: vec![],
                approaches_tried: vec![],
                what_would_make_feasible: "grant permission".into(),
                adjacent_alternatives: vec![],
                declared_at_turn: 1,
            },
            turns_spent_before_declaration: 1,
        },
        TraceEvent::SessionStarted {
            task_description: "test task".into(),
            git_branch: "main".into(),
            git_commit: "abc1234".into(),
            project_root: PathBuf::from("."),
            tier1_model: "unset".into(),
            tier2_model: "unset".into(),
            tier3_model: "unset".into(),
            token_budget: 35_000,
            complexity: Some(TaskComplexity::Moderate),
        },
        TraceEvent::SessionEnded {
            final_status: SessionStatus::Completed,
            verdict: CompletionVerdict::Complete,
            total_tokens: 100,
            total_turns: 1,
            wall_time_seconds: 1,
            nodes_completed: 1,
            nodes_total: 1,
        },
        TraceEvent::UserOverrideRecorded {
            override_id: Uuid::new_v4(),
            override_type: "skip".into(),
            check_skipped: "tests".into(),
            failure_at_time: None,
            rerun_result: EosbRerunResult::NotPerformed,
        },
        TraceEvent::EsceClassified {
            esce_layer: EsceLayer::Code,
            confidence: EsceConfidence::High,
            root_signal: "compile error".into(),
            edit_authorized: true,
            tool_name: "run_command".into(),
            call_id,
        },
        TraceEvent::GitOperationPerformed {
            operation: GitOperation::Commit,
            gdes_findings: vec![GdesFinding {
                rule: GdesRule::AtomicScope,
                verdict: GdesVerdict::Pass,
                description: "single file".into(),
                correction_applied: None,
            }],
            commit_hash: Some("abc1234".into()),
            files_affected: vec![PathBuf::from("src/lib.rs")],
            protected_hunks_excluded: 0,
        },
        TraceEvent::ScsgAuditCompleted {
            package_name: "serde".into(),
            package_version: "1.0.0".into(),
            ecosystem: "cargo".into(),
            overall_verdict: "PASS".into(),
            gate_verdicts: [
                "PASS".into(),
                "PASS".into(),
                "PASS".into(),
                "PASS".into(),
                "PASS".into(),
            ],
            installed_version: None,
            blocking_reason: None,
        },
    ];

    for event in events {
        tracer.record(event).expect("record event");
    }
    let count: i64 = tracer.with_connection(|conn| {
        conn.query_row("SELECT COUNT(*) FROM action_trace", [], |r| r.get(0))
            .unwrap()
    });
    assert_eq!(count, 20);
    let mut delivered = 0;
    while rx.try_recv().is_ok() {
        delivered += 1;
    }
    assert_eq!(delivered, 20);
}
