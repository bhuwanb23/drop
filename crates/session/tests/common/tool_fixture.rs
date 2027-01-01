//! Temp-project fixtures for the sub-phase 3.3 real-tool tests:
//! indexed mini Rust projects (knowledge `run_index` + BM25
//! population, mirroring knowledge/tests/hybrid_tests.rs), real
//! services, a DB-backed tracer, and a dispatcher wired with the
//! production DdeGate.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agent_core::db;
use agent_core::trace::{create_session_with_tiers, Tracer};
use agent_core::types::SessionId;
use knowledge::coordinator::{run_index, IndexMode};
use knowledge::gcd::{GcdBudgets, GcdLayer};
use knowledge::hybrid::HybridSearcher;
use knowledge::readcache::ReadCache;
use knowledge::search::SearchService;
use serde_json::Value;
use session::ollama::llm::ParsedToolCall;
use session::toolcall::dispatch::Dispatcher;
use session::toolcall::tools::{real_registry, ToolServices};
use tools::{ToolContext, ToolOutput};
use uuid::Uuid;

pub fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "agent-tools-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::write(dir.join(".git/config"), "").unwrap();
    dir
}

fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (rel, content) in files {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
    }
}

pub struct Fixture {
    pub dir: PathBuf,
    pub db_path: PathBuf,
    pub session_id: SessionId,
    pub services: ToolServices,
    pub tracer: Arc<Tracer>,
    pub ctx: ToolContext,
}

impl Fixture {
    pub fn dispatcher(&self) -> Dispatcher {
        let mut dispatcher = Dispatcher::with_dde_defaults(
            real_registry(self.services.clone()),
            Arc::clone(&self.tracer),
            Arc::clone(&self.services.conn),
            true,
        );
        // SIM context access (4.1): same Arc the tools share.
        dispatcher.set_read_cache(Arc::clone(&self.services.read_cache));
        dispatcher
    }

    pub fn cleanup(&self) {
        fs::remove_dir_all(&self.dir).ok();
    }
}

/// Build a fixture: temp project with `files`, optionally indexed
/// (knowledge run_index + BM25 populate), session row created,
/// services + DB-backed tracer + tool context wired.
pub fn fixture(tag: &str, indexed: bool, files: &[(&str, &str)]) -> Fixture {
    let dir = temp_project(tag);
    write_files(&dir, files);
    let config = super::test_config();
    let knowledge_config = agent_core::config::KnowledgeConfig::default();
    let (index_conn, db_path) = db::open_project(&dir).unwrap();
    if indexed {
        run_index(
            &dir,
            index_conn,
            IndexMode::Full,
            0,
            &[],
            None,
            None,
            true,
            &knowledge_config,
            Arc::new(|_| {}),
        )
        .unwrap();
    }
    let session_id = {
        let conn = db::open(&db_path).unwrap();
        let session =
            create_session_with_tiers(&conn, "tools fixture", &dir, &config, None).unwrap();
        session.session_id
    };
    let conn = Arc::new(Mutex::new(db::open(&db_path).unwrap()));
    let cache = {
        let guard = conn.lock().unwrap();
        Arc::new(ReadCache::new(&guard, &session_id.to_string(), &dir).unwrap())
    };
    let gcd = Arc::new(GcdLayer::new(
        dir.clone(),
        Some(Arc::clone(&cache)),
        GcdBudgets::from_config(&knowledge_config),
    ));
    let searcher = if indexed {
        let svc_conn = db::open(&db_path).unwrap();
        let (svc, rebuilt) =
            SearchService::open_or_create(&dir.join(knowledge::SEARCH_INDEX_REL_PATH), &svc_conn)
                .unwrap();
        let entities: i64 = svc_conn
            .query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))
            .unwrap();
        if rebuilt || svc.num_docs() != entities as u64 {
            svc.populate_full(&svc_conn).unwrap();
        }
        Arc::new(
            HybridSearcher::new(Some(svc), None, 60, true)
                .with_root(dir.clone())
                .with_read_cache(Arc::clone(&cache))
                .with_gcd(Arc::clone(&gcd)),
        )
    } else {
        Arc::new(HybridSearcher::new(None, None, 60, true).with_root(dir.clone()))
    };
    let services = ToolServices {
        conn: Arc::clone(&conn),
        gcd,
        read_cache: cache,
        searcher,
        file_max_tokens: knowledge_config.gcd_file_max_tokens,
        preflight_gate: session::pha::sim::PreflightGate::from_phases(&config.phases),
    };
    let tracer = Arc::new(Tracer::new(
        db::open(&db_path).unwrap(),
        session_id,
        None,
        None,
        Arc::new(std::sync::atomic::AtomicU32::new(1)),
    ));
    let ctx = ToolContext {
        session_id,
        project_root: dir.clone(),
        tracer: Arc::clone(&tracer),
        turn: Arc::new(std::sync::atomic::AtomicU32::new(1)),
    };
    Fixture {
        dir,
        db_path,
        session_id,
        services,
        tracer,
        ctx,
    }
}

pub fn parsed_call(name: &str, arguments: Value) -> ParsedToolCall {
    ParsedToolCall {
        call_id: Uuid::new_v4(),
        tool_name: name.to_string(),
        raw_arguments_json: arguments.to_string(),
        arguments,
    }
}

pub fn content_json(output: &ToolOutput) -> Value {
    output.content.to_value()
}

/// (first non-test entity containing `needle`, first test entity
/// containing it) discovered from the indexed fixture graph.
pub fn entity_pair(conn: &rusqlite::Connection, needle: &str) -> (String, String) {
    let mut stmt = conn
        .prepare("SELECT qualified_name, is_test FROM code_entities")
        .unwrap();
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0))
        })
        .unwrap();
    let all: Vec<(String, bool)> = rows.collect::<Result<_, _>>().unwrap();
    let target = all
        .iter()
        .find(|(name, is_test)| !is_test && name.contains(needle))
        .expect("fixture target entity")
        .0
        .clone();
    let test = all
        .iter()
        .find(|(name, is_test)| *is_test && name.contains(needle))
        .expect("fixture test entity")
        .0
        .clone();
    (target, test)
}

/// First non-test entity whose qualified name contains `needle`.
pub fn first_entity(conn: &rusqlite::Connection, needle: &str) -> String {
    let mut stmt = conn
        .prepare("SELECT qualified_name FROM code_entities WHERE is_test = 0")
        .unwrap();
    let rows = stmt.query_map([], |row| row.get::<_, String>(0)).unwrap();
    rows.collect::<Result<Vec<_>, _>>()
        .unwrap()
        .into_iter()
        .find(|name| name.contains(needle))
        .expect("fixture entity")
}

/// Fenced TaskPlan JSON for scripted ORIENT turns (3.4 tests).
pub fn fenced_plan(targets: &[&str], tests: &[&str], complexity: &str) -> String {
    format!(
        "```json\n{}\n```",
        serde_json::json!({
            "target_entities": targets,
            "dependency_entities": [],
            "test_coverage": tests,
            "risk_flags": [],
            "estimated_complexity": complexity,
        })
    )
}

/// Standard indexed fixture source set (mini cargo project whose
/// single test passes).
pub const INDEXED_FILES: [(&str, &str); 3] = [
    (
        "Cargo.toml",
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    ),
    (
        "src/lib.rs",
        "/// Alpha helper docs.\npub fn alpha() -> i32 { 1 }\n\
         /// Beta helper docs.\npub fn beta() -> i32 { 2 }\n\n\
         #[cfg(test)]\nmod tests {\n    #[test]\n    fn alpha_is_one() {\n        assert_eq!(super::alpha(), 1);\n    }\n}\n",
    ),
    (
        "src/greet.rs",
        "pub fn greet() -> &'static str {\n    \"hello\"\n}\n",
    ),
];
