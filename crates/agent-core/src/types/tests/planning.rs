use std::collections::HashMap;
use std::path::PathBuf;

use uuid::Uuid;

use super::super::*;
use super::fixed_time;

#[test]
fn session_planning_tool_and_code_types_serialize() {
    let now = fixed_time();
    let sid = SessionId::new();
    let eid = EntityId::new();
    let cid = ConstraintId::new();
    let call_id = Uuid::new_v4();

    // Group 3: session and budget.
    let session = Session {
        session_id: sid,
        task_description: "add tests".into(),
        status: SessionStatus::Running,
        phase: Phase::Plan,
        complexity: Some(TaskComplexity::Simple),
        token_budget: 15_000,
        tokens_used: 0,
        overhead_tokens: 0,
        total_turns: 0,
        phase_turns: 0,
        tier1_model: "qwen".into(),
        tier2_model: "qwen".into(),
        tier3_model: "qwen".into(),
        git_branch: "main".into(),
        git_commit: "abc".into(),
        project_root: PathBuf::from("."),
        created_at: now,
        updated_at: now,
        completed_at: None,
        budget_tracker: BudgetTracker {
            task_budget: 15_000,
            tokens_used: 0,
            current_state: BudgetState::Nominal,
            state_history: vec![(BudgetState::Nominal, 0)],
            circuit_breaker: CircuitBreakerState {
                error_counts: HashMap::new(),
                trip_state: CircuitTripState::Closed,
                tripped_at: None,
                cooldown_until: None,
            },
        },
    };
    assert!(serde_json::to_value(&session).is_ok());

    let _phase_state = PhaseState {
        phase: Phase::Orient,
        turn_count: 0,
        max_turns: 5,
        context_token_budget: 8000,
        tool_names_available: vec!["search_code".into()],
        model_tier: 1,
        entered_at: now,
    };

    // Group 4: planning.
    let tdg_node = TDGNode {
        node_id: NodeId(0),
        entity_name: "crate::foo".into(),
        file_path: PathBuf::from("src/lib.rs"),
        change_type: ChangeType::Fix,
        change_description: "fix foo".into(),
        covering_tests: vec!["tests::foo".into()],
        constraints: vec![ConstraintRef {
            constraint_id: cid,
            summary: "keep signature".into(),
        }],
        community_id: 1,
        estimated_complexity_score: 1,
        is_database_entity: false,
        is_test_entity: false,
        is_derived_entity: false,
        must_edit: true,
        done: false,
        qualified_name: "crate::foo".into(),
        line_start: None,
        line_end: None,
        language: None,
        body_hash: None,
        is_public: false,
        knowledge_graph_missing: false,
    };
    let task_plan = TaskPlan {
        plan_id: Uuid::new_v4(),
        session_id: sid,
        created_at: now,
        raw_task: "add tests".into(),
        target_entities: vec!["crate::foo".into()],
        dependency_entities: vec![],
        test_entities: vec!["tests::foo".into()],
        risk_flags: vec![RiskFlag {
            flag_type: RiskFlagType::NoTestCoverage,
            description: "no tests".into(),
            affected_entities: vec!["crate::foo".into()],
        }],
        estimated_complexity: TaskComplexity::Simple,
        has_database_changes: false,
        has_concurrent_code: false,
        has_ui_changes: false,
        ambiguities: vec![],
        extraction_strategy: ExtractionStrategy::Heuristic,
    };
    let task_plan_full = TaskPlanFull {
        task_plan,
        nodes: vec![tdg_node.clone()],
        edges: vec![TDGEdge {
            from_node: NodeId(1),
            to_node: NodeId(0),
            edge_type: EdgeType::Calls,
            reason: "caller first".into(),
        }],
        parallel_groups: vec![vec![NodeId(0)]],
        critical_path: vec![NodeId(0)],
        topological_order: vec![NodeId(0)],
        multi_agent_viable: false,
        complexity: TaskComplexity::Simple,
        token_budget: 15_000,
        cyclic_groups: vec![],
        community_span: 1,
        knowledge_graph_missing_nodes: vec![],
        constraint_document: None,
        validation_result: None,
        plan_quality_score: 0.0,
        estimated_turns: 3,
    };
    let plan_json = serde_json::to_string(&task_plan_full).unwrap();
    let plan_back: TaskPlanFull = serde_json::from_str(&plan_json).unwrap();
    assert_eq!(plan_back, task_plan_full);
    let node_json = serde_json::to_string(&tdg_node).unwrap();
    let node_back: TDGNode = serde_json::from_str(&node_json).unwrap();
    assert_eq!(node_back, tdg_node);

    let _constraint = Constraint {
        constraint_id: cid,
        priority: 1,
        category: ConstraintCategory::TypeContract,
        description: "fn foo returns bool".into(),
        machine_checkable: true,
        machine_check_spec: Some("{}".into()),
        source: "user".into(),
        violation_count: 0,
    };

    // Group 6: tool and action.
    let tool_call = ToolCall {
        call_id,
        session_id: sid,
        turn_number: 1,
        tool_name: "read_file".into(),
        parameters: serde_json::json!({"path": "src/lib.rs"}),
        requested_at: now,
    };
    let tool_result = ToolResult {
        call_id,
        tool_name: "read_file".into(),
        trl_stage_reached: 6,
        success: true,
        output: serde_json::json!({"text": "fn main() {}"}),
        error: None,
        evidence_hash: "abc".into(),
        esce_layer: Some(EsceLayer::Code),
        duration_ms: 3,
        cache_hit: false,
    };
    let trace = ActionTrace {
        trace_id: TraceId::new(),
        session_id: sid,
        turn_number: 1,
        phase: Phase::Execute,
        action_type: ActionType::ToolResult,
        tool_name: Some("read_file".into()),
        tool_call_id: Some(call_id),
        payload: serde_json::json!({}),
        evidence_hash: Some("abc".into()),
        esce_layer: None,
        pevg_score: Some(0.5),
        forward_signals: 1,
        backward_signals: 0,
        tokens_this_turn: 50,
        duration_ms: 3,
        created_at: now,
        notes: None,
    };
    assert!(serde_json::to_value((&tool_call, &tool_result, &trace)).is_ok());

    // Full JSON round-trips (serialize -> deserialize -> equal) for group 6.
    let call_back: ToolCall =
        serde_json::from_str(&serde_json::to_string(&tool_call).unwrap()).unwrap();
    assert_eq!(call_back, tool_call);
    let result_back: ToolResult =
        serde_json::from_str(&serde_json::to_string(&tool_result).unwrap()).unwrap();
    assert_eq!(result_back, tool_result);
    let trace_back: ActionTrace =
        serde_json::from_str(&serde_json::to_string(&trace).unwrap()).unwrap();
    assert_eq!(trace_back, trace);

    // Group 7: code entities.
    let entity = CodeEntity {
        entity_id: eid,
        name: "foo".into(),
        qualified_name: "crate::foo".into(),
        entity_type: EntityType::Function,
        file_path: PathBuf::from("src/lib.rs"),
        line_start: 1,
        line_end: 3,
        language: Language::Rust,
        signature: "fn foo() -> bool".into(),
        body: None,
        body_hash: "hash".into(),
        community_id: Some(1),
        is_test: false,
        is_derived: false,
        is_public: true,
        doc_comment: None,
        indexed_at: now,
        git_commit: "abc".into(),
    };
    let community = Community {
        community_id: 1,
        member_entity_ids: vec![eid],
        name: "core".into(),
        dominant_language: Language::Rust,
        internal_edge_weight: 1.0,
        external_edge_weight: 0.5,
    };
    let edge = EntityEdge {
        edge_id: Uuid::new_v4(),
        from_entity_id: eid,
        to_entity_id: EntityId::new(),
        edge_type: EdgeType::References,
        weight: 0.5,
        git_commit: "abc".into(),
    };
    let search_result = SearchResult {
        entity: entity.clone(),
        bm25_score: 1.0,
        semantic_score: 0.8,
        rrf_score: 0.9,
        rank: 1,
        match_reason: MatchReason::ExactNameMatch,
    };
    assert!(serde_json::to_value((&entity, &community, &edge, &search_result)).is_ok());
}
