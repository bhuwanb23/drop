use std::str::FromStr;

use uuid::Uuid;

use super::super::*;

#[test]
fn phase_order_and_roundtrip() {
    assert!(Phase::Orient < Phase::Plan);
    assert!(Phase::Plan < Phase::Execute);
    assert!(Phase::Execute < Phase::Verify);
    for phase in [Phase::Orient, Phase::Plan, Phase::Execute, Phase::Verify] {
        assert_eq!(Phase::from_str(&phase.to_string()).unwrap(), phase);
    }
    assert_eq!(Phase::Execute.to_string(), "EXECUTE");
    assert_eq!(serde_json::to_string(&Phase::Plan).unwrap(), "\"PLAN\"");
}

#[test]
fn budget_and_severity_order() {
    assert!(BudgetState::Nominal < BudgetState::Warning);
    assert!(BudgetState::Warning < BudgetState::Critical);
    assert!(BudgetState::Critical < BudgetState::Exhausted);
    assert!(Severity::Blocker > Severity::Warning);
    assert!(Severity::Warning > Severity::Info);
    assert_eq!(BudgetState::Warning.to_string(), "WARNING");
    assert_eq!(
        BudgetState::from_str("CRITICAL").unwrap(),
        BudgetState::Critical
    );
}

#[test]
fn db_strings_match_schema() {
    assert_eq!(EdgeType::Calls.to_string(), "Calls");
    assert_eq!(EntityType::Constructor.to_string(), "Constructor");
    assert_eq!(Language::Rust.to_string(), "rust");
    assert_eq!(EsceLayer::Code.to_string(), "C");
    assert_eq!(FailureClass::NewFailure.to_string(), "NEW_FAILURE");
    assert_eq!(ActionType::ToolCall.to_string(), "TOOL_CALL");
    assert_eq!(SessionStatus::Running.to_string(), "RUNNING");
    assert_eq!(TestStatus::Pass, TestStatus::Pass);
    assert_eq!(MatchReason::Hybrid.to_string(), "HYBRID");
    assert_eq!(GdesVerdict::Blocked.to_string(), "BLOCKED");
    assert_eq!(VfepStatus::Pass.to_string(), "PASS");
    assert_eq!(ProcessStatus::Running.to_string(), "RUNNING");
    assert_eq!(EsceConfidence::High.to_string(), "HIGH");
    assert_eq!(FeasibilityCheckType::Api.to_string(), "API");
}

#[test]
fn language_from_extension() {
    let cases = [
        ("rs", Language::Rust),
        ("py", Language::Python),
        ("ts", Language::TypeScript),
        ("tsx", Language::TypeScript),
        ("js", Language::JavaScript),
        ("jsx", Language::JavaScript),
        ("go", Language::Go),
        ("java", Language::Java),
        ("c", Language::C),
        ("h", Language::C),
        ("cpp", Language::Cpp),
        ("cc", Language::Cpp),
        ("hh", Language::Cpp),
        ("rb", Language::Ruby),
        ("toml", Language::Toml),
        ("json", Language::Json),
        ("yaml", Language::Yaml),
        ("yml", Language::Yaml),
        ("sql", Language::Sql),
        ("html", Language::Html),
        ("htm", Language::Html),
        ("css", Language::Css),
        ("scss", Language::Css),
        ("sass", Language::Css),
        ("less", Language::Css),
        ("xyz", Language::Unknown),
        ("makefile", Language::Unknown),
    ];
    for (ext, expected) in cases {
        assert_eq!(Language::from_extension(ext), expected, "ext: {ext}");
    }
    assert_eq!(Language::from_extension(".RS"), Language::Rust);
}

#[test]
fn change_type_prefixes() {
    assert_eq!(ChangeType::Fix.conventional_prefix(), "fix:");
    assert_eq!(ChangeType::Feature.conventional_prefix(), "feat:");
    assert_eq!(ChangeType::Refactor.conventional_prefix(), "refactor:");
    assert_eq!(ChangeType::Test.conventional_prefix(), "test:");
    assert_eq!(
        ChangeType::Migration.conventional_prefix(),
        "chore(migration):"
    );
    assert_eq!(ChangeType::Dependency.conventional_prefix(), "deps:");
    assert_eq!(ChangeType::Documentation.conventional_prefix(), "docs:");
    assert_eq!(ChangeType::Chore.conventional_prefix(), "chore:");
}

#[test]
fn identifier_types() {
    let raw = Uuid::new_v4();
    let sid = SessionId::from(raw);
    assert_eq!(sid.to_string(), raw.to_string());
    assert_eq!(SessionId::from_str(&sid.to_string()).unwrap(), sid);
    assert_ne!(TraceId::new(), TraceId::new());

    let node = NodeId(3);
    assert_eq!(node.to_string(), "3");
    assert_eq!(NodeId::from_str("3").unwrap(), node);
    assert!(node > NodeId(2));
}

#[test]
fn error_display_and_boxing() {
    let err = AgentError::Budget {
        state: BudgetState::Exhausted,
        tokens_used: 150_000,
        budget: 150_000,
    };
    assert!(err.to_string().contains("EXHAUSTED"));

    let declaration = ImpossibilityDeclaration {
        category: FeasibilityCheckType::Permission,
        confidence: EsceConfidence::High,
        specific_constraint: "no write access".into(),
        evidence_chain: vec![],
        approaches_tried: vec![],
        what_would_make_feasible: "grant write access".into(),
        adjacent_alternatives: vec![],
        declared_at_turn: 4,
    };
    let declaration_json = serde_json::to_string(&declaration).unwrap();
    let declaration_back: ImpossibilityDeclaration =
        serde_json::from_str(&declaration_json).unwrap();
    assert_eq!(declaration_back, declaration);
    let infeasible = AgentError::Infeasible {
        declaration: Box::new(declaration),
    };
    assert!(infeasible.to_string().contains("infeasible"));

    let config = AgentError::Config {
        message: "bad host".into(),
        field: Some("ollama.host".into()),
    };
    assert!(config.to_string().contains("ollama.host"));

    let _: Box<dyn std::error::Error> = Box::new(AgentError::Internal {
        message: "bug".into(),
        context: None,
    });
}

#[test]
fn audit_enum_roundtrip_and_orderings() {
    let phase_json = serde_json::to_string(&Phase::Execute).unwrap();
    assert_eq!(phase_json, "\"EXECUTE\"");
    assert_eq!(
        serde_json::from_str::<Phase>(&phase_json).unwrap(),
        Phase::Execute
    );
    let budget_json = serde_json::to_string(&BudgetState::Warning).unwrap();
    assert_eq!(budget_json, "\"WARNING\"");
    assert_eq!(
        serde_json::from_str::<BudgetState>(&budget_json).unwrap(),
        BudgetState::Warning
    );
    let failure_json = serde_json::to_string(&FailureClass::NewFailure).unwrap();
    assert_eq!(failure_json, "\"NEW_FAILURE\"");
    assert_eq!(
        serde_json::from_str::<FailureClass>(&failure_json).unwrap(),
        FailureClass::NewFailure
    );
    let severity_json = serde_json::to_string(&Severity::Blocker).unwrap();
    assert_eq!(severity_json, "\"BLOCKER\"");
    assert_eq!(
        serde_json::from_str::<Severity>(&severity_json).unwrap(),
        Severity::Blocker
    );
    // 0.2 schema stores ESCE layers as C/E/D/N letters.
    let esce_json = serde_json::to_string(&EsceLayer::Environment).unwrap();
    assert_eq!(esce_json, "\"E\"");
    assert_eq!(
        serde_json::from_str::<EsceLayer>(&esce_json).unwrap(),
        EsceLayer::Environment
    );
    let status_json = serde_json::to_string(&SessionStatus::Halted).unwrap();
    assert_eq!(status_json, "\"HALTED\"");
    assert_eq!(
        serde_json::from_str::<SessionStatus>(&status_json).unwrap(),
        SessionStatus::Halted
    );

    let phases = [Phase::Orient, Phase::Plan, Phase::Execute, Phase::Verify];
    for pair in phases.windows(2) {
        assert!(pair[0] < pair[1]);
    }
    for i in 0..phases.len() {
        for j in (i + 1)..phases.len() {
            assert!(phases[i] < phases[j]);
        }
    }
    assert!(BudgetState::Nominal < BudgetState::Warning);
    assert!(BudgetState::Warning < BudgetState::Critical);
    assert!(BudgetState::Critical < BudgetState::Exhausted);
    assert!(Severity::Info < Severity::Warning);
    assert!(Severity::Warning < Severity::Blocker);
    assert!(TaskComplexity::Simple < TaskComplexity::Moderate);
    assert!(TaskComplexity::Moderate < TaskComplexity::Complex);

    // Remaining variants from the checklist 4.1 matrix. ESCE layers use the
    // single-letter DB forms (C/D/E/N), not CODE/ENVIRONMENT/... words.
    for (variant, expected) in [
        (BudgetState::Nominal, "NOMINAL"),
        (BudgetState::Exhausted, "EXHAUSTED"),
    ] {
        assert_eq!(variant.to_string(), expected);
        assert_eq!(BudgetState::from_str(expected).unwrap(), variant);
    }
    for (variant, expected) in [
        (FailureClass::PreExisting, "PRE_EXISTING"),
        (FailureClass::NewlyFlaky, "NEWLY_FLAKY"),
        (FailureClass::KnownFlaky, "KNOWN_FLAKY"),
    ] {
        assert_eq!(variant.to_string(), expected);
        assert_eq!(FailureClass::from_str(expected).unwrap(), variant);
    }
    for (variant, expected) in [(Severity::Info, "INFO"), (Severity::Warning, "WARNING")] {
        assert_eq!(variant.to_string(), expected);
        assert_eq!(Severity::from_str(expected).unwrap(), variant);
    }
    for (variant, expected) in [
        (EsceLayer::Code, "C"),
        (EsceLayer::Dependency, "D"),
        (EsceLayer::Network, "N"),
    ] {
        assert_eq!(variant.to_string(), expected);
        assert_eq!(EsceLayer::from_str(expected).unwrap(), variant);
    }
    for (variant, expected) in [
        (SessionStatus::Completed, "COMPLETED"),
        (SessionStatus::Failed, "FAILED"),
    ] {
        assert_eq!(variant.to_string(), expected);
        assert_eq!(SessionStatus::from_str(expected).unwrap(), variant);
    }
}

#[test]
fn all_agent_error_variants_construct() {
    let variants: Vec<AgentError> = vec![
        AgentError::Config {
            message: "m".into(),
            field: Some("ollama.host".into()),
        },
        AgentError::Database {
            message: "m".into(),
            query: Some("SELECT 1".into()),
        },
        AgentError::Ollama {
            message: "m".into(),
            model: Some("qwen".into()),
            status_code: Some(404),
        },
        AgentError::Tool {
            tool_name: "edit_file".into(),
            stage: 2,
            message: "m".into(),
        },
        AgentError::Io {
            message: "m".into(),
            path: Some(std::path::PathBuf::from("src/lib.rs")),
        },
        AgentError::Git {
            message: "m".into(),
            operation: "commit".into(),
        },
        AgentError::Parse {
            message: "m".into(),
            location: Some("line 1".into()),
        },
        AgentError::Validation {
            message: "m".into(),
            findings: vec!["f".into()],
        },
        AgentError::Budget {
            state: BudgetState::Critical,
            tokens_used: 90,
            budget: 100,
        },
        AgentError::Infeasible {
            declaration: Box::new(ImpossibilityDeclaration {
                category: FeasibilityCheckType::Dependency,
                confidence: EsceConfidence::Medium,
                specific_constraint: "c".into(),
                evidence_chain: vec![],
                approaches_tried: vec![],
                what_would_make_feasible: "x".into(),
                adjacent_alternatives: vec![],
                declared_at_turn: 1,
            }),
        },
        AgentError::Interrupted {
            checkpoint_exists: true,
        },
        AgentError::NotFound {
            item_type: "session".into(),
            identifier: "abc".into(),
        },
        AgentError::Timeout {
            operation: "ollama".into(),
            duration_seconds: 30,
        },
        AgentError::Security {
            message: "m".into(),
            finding: "f".into(),
        },
        AgentError::Internal {
            message: "m".into(),
            context: None,
        },
    ];
    assert_eq!(variants.len(), 15);
    for variant in &variants {
        assert!(!variant.to_string().is_empty());
    }
}
