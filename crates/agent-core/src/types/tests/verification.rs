use std::path::PathBuf;

use uuid::Uuid;

use super::super::*;
use super::fixed_time;

#[test]
fn evidence_verification_env_and_git_types_serialize() {
    let now = fixed_time();
    let sid = SessionId::new();

    // Group 5: evidence.
    let pass_layer = |layer: u8| VfepLayerResult {
        layer,
        status: VfepStatus::Pass,
        tests_run: 1,
        tests_passed: 1,
        tests_failed: 0,
        duration_ms: 5,
        findings: vec![VfepFinding {
            severity: Severity::Info,
            layer,
            description: "ok".into(),
            location: None,
            test_id: None,
            classification: None,
        }],
    };
    let vfep_results = VfepResults {
        l1_syntax_lint: pass_layer(1),
        l2_existing_tests: pass_layer(2),
        l2_5_business: pass_layer(2),
        l3_typecheck: pass_layer(3),
        l4_generated_tests: None,
        l5_full_suite: pass_layer(5),
    };
    let verification_integrity = VerificationIntegrityResult {
        tig_verdict: TigOverallVerdict::Clean,
        tig_findings: vec![TigFinding {
            finding_type: TigFindingType::MutantSurvived,
            test_file: PathBuf::from("tests/foo.rs"),
            test_name: "foo".into(),
            location: "tests/foo.rs:10".into(),
            detail: "mutant survived".into(),
            severity: Severity::Warning,
            nqd_contribution: -1,
        }],
        bard_summary: BardSummary {
            total_tests_run: 1,
            new_failures: 0,
            pre_existing: 0,
            newly_flaky: 0,
            known_flaky: 0,
            passed: 1,
            regressions_fixed: 0,
        },
        eosb_events: vec![EosbEvent {
            turn_number: 1,
            trigger_type: EosbTriggerType::ErrorDismissal,
            user_message_excerpt: "ignore that error".into(),
            rerun_performed: true,
            rerun_result: EosbRerunResult::Contradicted,
            override_accepted: false,
        }],
        mutation_score: None,
    };
    let evidence = CompletionEvidence {
        task_id: Uuid::new_v4(),
        session_id: sid,
        completed_at: now,
        total_tokens_used: 100,
        total_turns: 2,
        wall_time_seconds: 1,
        dde_criteria: DdeCriteria {
            entity_edited: CriteriaResult::Pass,
            caller_updated: CriteriaResult::NotRequired {
                justification: "no callers".into(),
            },
            tests_pass: CriteriaResult::Partial {
                passing: vec!["foo".into()],
                failing: vec![],
            },
            lint_pass: CriteriaResult::Fail {
                reason: "warning".into(),
            },
            all_nodes_complete: CriteriaResult::Pass,
        },
        vfep_results,
        verification_integrity,
        edit_integrity: EditIntegrityResult {
            total_edits: 1,
            successful_edits: 1,
            fuzzy_matched_edits: 0,
            placeholder_found: false,
            style_violations: 0,
            derived_file_blocks: 0,
        },
        domain_verification: Some(DomainVerificationResult {
            visual: None,
            concurrency: None,
            supply_chain: None,
        }),
        user_overrides: vec![UserOverrideSummary {
            turn_number: 1,
            trigger_type: EosbTriggerType::ConfidencePressure,
            claimed_check: "tests".into(),
            rerun_result: EosbRerunResult::Confirmed,
            override_accepted: true,
        }],
        entities_modified: vec!["crate::foo".into()],
        files_modified: vec![PathBuf::from("src/lib.rs")],
        summary: "fixed foo".into(),
        verdict: CompletionVerdict::Complete,
        blocking_reasons: vec![],
    };
    let evidence_json = serde_json::to_string(&evidence).unwrap();
    let evidence_back: CompletionEvidence = serde_json::from_str(&evidence_json).unwrap();
    assert_eq!(evidence_back, evidence);

    // Group 8: verification.
    let _baseline = TestBaseline {
        test_id: "tests::foo".into(),
        test_file: PathBuf::from("tests/foo.rs"),
        status: TestStatus::Fail {
            output: "failed".into(),
        },
        output_hash: None,
        duration_ms: Some(4),
        git_commit: "abc".into(),
        recorded_at: now,
    };
    let test_result = TestResult {
        test_id: "tests::foo".into(),
        status: TestStatus::Skip {
            reason: Some("ignored".into()),
        },
        classification: FailureClass::PreExisting,
        duration_ms: None,
        is_flaky: false,
        rerun_count: 2,
    };
    assert!(serde_json::to_value(&test_result).is_ok());

    // Group 9: process and environment.
    let process = ProcessRecord {
        process_id: Uuid::new_v4(),
        pid: Some(42),
        session_id: sid,
        command: "cargo run".into(),
        purpose: "server".into(),
        status: ProcessStatus::Running,
        lifecycle: ProcessLifecycle::Persistent,
        health_check: Some(ProcessHealthCheck {
            check_type: HealthCheckType::TcpPort,
            target: "3000".into(),
            last_checked_at: Some(now),
            last_result: HealthCheckResult::Healthy,
        }),
        port_bindings: vec![3000],
        working_dir: PathBuf::from("."),
        started_at: Some(now),
        stopped_at: None,
        exit_code: None,
        last_output_lines: vec!["listening".into()],
    };
    let esce = EsceClassification {
        layer: EsceLayer::Dependency,
        confidence: EsceConfidence::Medium,
        root_signal: "package not found".into(),
        evidence_chain: vec!["error[E0432]".into()],
        edit_authorized: false,
        recommended_action: "install package".into(),
        probe_results: vec![EsceProbeResult {
            probe_type: "which".into(),
            command: "which node".into(),
            output: "missing".into(),
            conclusion: "no runtime".into(),
        }],
    };
    let feasibility = FeasibilityCheck {
        check_type: FeasibilityCheckType::Permission,
        phase: FeasibilityPhase::PreTask,
        result: FeasibilityResult::FeasibleWithChange {
            required_change: "chmod +w".into(),
        },
        evidence: vec!["read-only".into()],
        approaches_tried: vec![],
        turn_number: None,
    };
    assert!(serde_json::to_value((&process, &esce, &feasibility)).is_ok());

    // Group 10: git and schema.
    let commit = CommitInfo {
        commit_hash: None,
        message: "fix: foo".into(),
        change_type: ChangeType::Fix,
        scope: "core".into(),
        files_changed: vec![PathBuf::from("src/lib.rs")],
        author_hunks: 1,
        protected_hunks_excluded: 0,
        gdes_findings: vec![GdesFinding {
            rule: GdesRule::AtomicScope,
            verdict: GdesVerdict::Pass,
            description: "single scope".into(),
            correction_applied: None,
        }],
    };
    let hunk = ProtectedHunk {
        file_path: PathBuf::from("src/lib.rs"),
        hunk_index: 0,
        line_start: 10,
        line_end: 12,
        content_hash: "hash".into(),
        content_preview: "// todo".into(),
    };
    let sami = SamiSafetyCheck {
        check_number: 1,
        check_name: "drop column".into(),
        result: SamiCheckResult::Block {
            reason: "drops data".into(),
            required_alternative: "keep column".into(),
        },
        finding: Some("data loss".into()),
        suggested_fix: Some("make nullable".into()),
    };
    let table_id = Uuid::new_v4();
    let table = SchemaTable {
        table_id,
        name: "sessions".into(),
        schema_name: "main".into(),
        row_count_estimate: Some(1),
        has_data: true,
        indexed_at: now,
        git_commit: "abc".into(),
    };
    let column = SchemaColumn {
        column_id: Uuid::new_v4(),
        table_id,
        name: "id".into(),
        data_type: "TEXT".into(),
        nullable: false,
        default_value: None,
        position: 0,
        is_primary_key: true,
    };
    let schema_constraint = SchemaConstraint {
        constraint_id: Uuid::new_v4(),
        table_id,
        name: "pk_sessions".into(),
        constraint_type: "PRIMARY KEY".into(),
        column_ids: vec![column.column_id],
        ref_table_id: None,
        ref_column_ids: vec![],
        cascade_delete: None,
        cascade_update: None,
        is_deferrable: false,
    };
    let migration = MigrationRecord {
        migration_id: Uuid::new_v4(),
        file_path: PathBuf::from("migrations/001.sql"),
        version_string: "001".into(),
        version_order: 1,
        checksum: "abc".into(),
        applied_at: Some(now),
        reversible: true,
        lock_risk: None,
        operations: vec![],
        git_commit: "abc".into(),
    };
    assert!(serde_json::to_value((&commit, &hunk, &sami)).is_ok());
    assert!(serde_json::to_value((&table, &column, &schema_constraint, &migration)).is_ok());
}
