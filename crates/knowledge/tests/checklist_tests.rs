//! Phase 1 Complete Checklist behavioral harness: measured
//! boxes not covered by earlier suites (§2.5-2.7, §4.4-4.7,
//! §6.1-6.7 seams, §7.5, §8.2-8.6, §9.3-9.5, §11 timings,
//! §13.2 ordering). Latency bounds are debug-generous; actuals
//! are printed for the sign-off record (run with --nocapture).
#![allow(clippy::unwrap_used, clippy::panic)]

use agent_core::config::KnowledgeConfig;
use agent_core::db;
use agent_core::types::{EntityType, Language};
use knowledge::coordinator::{run_index, IndexMode, PipelineProgress};
use knowledge::embed::EmbeddingService;
use knowledge::search::{SearchOptions, SearchService};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("agent-check-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (rel, content) in files {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content).unwrap();
    }
    root
}

fn noop() -> Arc<dyn Fn(PipelineProgress) + Send + Sync> {
    Arc::new(|_| {})
}

fn run_with(
    root: &Path,
    db_name: &str,
    embedding: Option<&EmbeddingService>,
) -> knowledge::coordinator::IndexResult {
    run_index(
        root,
        db::open(&root.join(".agent").join(db_name)).unwrap(),
        IndexMode::Full,
        1,
        &[],
        embedding,
        Some(1.0),
        true,
        &KnowledgeConfig::default(),
        noop(),
    )
    .unwrap()
}

fn open_db(root: &Path, db_name: &str) -> rusqlite::Connection {
    db::open(&root.join(".agent").join(db_name)).unwrap()
}

fn names_by_id(conn: &rusqlite::Connection, ids: &[String]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for id in ids {
        let name: String = conn
            .query_row(
                "SELECT name FROM code_entities WHERE entity_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap_or_default();
        out.insert(id.clone(), name);
    }
    out
}

/// §2.1/§2.2 — every declared language parses; extension map.
#[test]
fn s2_languages_parse_and_map() {
    for (ext, want) in [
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
        ("xyz", Language::Unknown),
    ] {
        assert_eq!(Language::from_extension(ext), want, ".{ext}");
    }
    let root = project(
        "langs",
        &[
            ("a.rs", "pub fn af() {}\n"),
            ("b.py", "def bf():\n    pass\n"),
            ("c.ts", "export function cf(): number { return 1; }\n"),
            ("d.js", "function df() { return 1; }\n"),
            ("e.go", "package main\n\nfunc ef() int { return 1 }\n"),
            ("f.java", "class Cf { int mf() { return 1; } }\n"),
            ("g.c", "int gf(void) { return 1; }\n"),
            ("h.cpp", "int hf() { return 1; }\n"),
            ("i.rb", "def rf\n  1\nend\n"),
        ],
    );
    run_with(&root, "agent.db", None);
    let conn = open_db(&root, "agent.db");
    for lang in [
        "rust",
        "python",
        "typescript",
        "javascript",
        "go",
        "java",
        "c",
        "cpp",
        "ruby",
    ] {
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM code_entities WHERE language = ?1",
                [lang],
                |r| r.get(0),
            )
            .unwrap();
        assert!(n > 0, "language {lang} produced entities");
    }
}

/// §2.5 qualified names + §2.6/§7.5 determinism across two Full
/// rebuilds; single-file edit changes only that file's hashes.
#[test]
fn s25_s26_qualified_names_and_determinism() {
    let files: &[(&str, &str)] = &[
        (
            "src/auth.rs",
            "pub mod token {\n    pub fn validate_token(t: &str) -> bool { !t.is_empty() }\n}\n\
             pub struct Token { pub value: String }\n\
             impl Token {\n    pub fn is_valid(&self) -> bool { !self.value.is_empty() }\n}\n",
        ),
        (
            "src/caller.rs",
            "pub fn entry(t: &str) -> bool { validate_token(t) }\n",
        ),
        (
            "pkg/util.py",
            "def helper():\n    return 1\n\n\nclass Widget:\n    def render(self):\n        return 2\n",
        ),
    ];
    let root = project("names", files);
    run_with(&root, "a.db", None);
    run_with(&root, "b.db", None);
    let snap = |db: &str| -> HashMap<String, (String, String, i64)> {
        let conn = open_db(&root, db);
        let mut stmt = conn
            .prepare("SELECT entity_id, body_hash, file_path, community_id FROM code_entities")
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .unwrap();
        rows.map(|r| {
            let (id, hash, file, comm) = r.unwrap();
            (id, (hash, file, comm))
        })
        .collect()
    };
    let first = snap("a.db");
    assert_eq!(
        first,
        snap("b.db"),
        "two Full rebuilds identical (§2.6/§7.5)"
    );

    let conn = open_db(&root, "a.db");
    let vt: String = conn
        .query_row(
            "SELECT qualified_name FROM code_entities WHERE name = 'validate_token'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        vt.contains("::validate_token") && vt.contains("token"),
        "qname: {vt}"
    );
    let iv: String = conn
        .query_row(
            "SELECT qualified_name FROM code_entities WHERE name = 'is_valid'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(iv.contains("Token"), "impl type in qname: {iv}");
    let crate_lit: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM code_entities WHERE qualified_name LIKE 'crate::%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(crate_lit, 0, "no literal crate:: qnames");
    let py: String = conn
        .query_row(
            "SELECT qualified_name FROM code_entities WHERE name = 'helper' AND language = 'python'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(py.contains('.') && !py.contains("::"), "python qname: {py}");

    // Edit one line in auth.rs only; rebuild; other files' hashes hold.
    std::fs::write(
        root.join("src/auth.rs"),
        "pub mod token {\n    pub fn validate_token(t: &str) -> bool { t.len() > 0 }\n}\n\
         pub struct Token { pub value: String }\n\
         impl Token {\n    pub fn is_valid(&self) -> bool { !self.value.is_empty() }\n}\n",
    )
    .unwrap();
    run_with(&root, "c.db", None);
    let third = snap("c.db");
    assert_eq!(first.len(), third.len());
    for (id, (hash, file, _)) in &first {
        let (hash3, _, _) = &third[id];
        if file != "src/auth.rs" {
            assert_eq!(hash, hash3, "unchanged file entity keeps hash: {id}");
        }
    }
    let changed_auth = first
        .iter()
        .filter(|(id, (h, f, _))| f == "src/auth.rs" && third[*id].0 != *h)
        .count();
    assert!(changed_auth >= 1, "edited entity hash changed");
}

/// §4.4 tokenizer, §4.5 boost, §4.7 filter, §4.6 latency.
#[test]
fn s4_bm25_tokenizer_boost_filter_latency() {
    let root = project(
        "bm25",
        &[
            (
                "src/auth.rs",
                "pub mod token {\n    pub fn validate_token(t: &str) -> bool { !t.is_empty() }\n}\n\
                 pub struct SessionThing { pub id: u32 }\n",
            ),
            (
                "src/other.rs",
                "/// validate token handling for diagnostics only.\npub fn unrelated() {}\n",
            ),
        ],
    );
    run_with(&root, "agent.db", None);
    let conn = open_db(&root, "agent.db");
    let dir = root.join(knowledge::SEARCH_INDEX_REL_PATH);
    let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
    let opts = |filter: Option<Vec<EntityType>>| SearchOptions {
        limit: 30,
        internal_limit: None,
        entity_type_filter: filter,
        language_filter: None,
        exclude_tests: false,
        community_bias: None,
    };
    let hit_names = |q: &str| -> Vec<String> {
        let hits = svc.search(&conn, q, &opts(None)).unwrap();
        let ids: Vec<String> = hits.iter().map(|h| h.entity_id.clone()).collect();
        let by_id = names_by_id(&conn, &ids);
        hits.iter().map(|h| by_id[&h.entity_id].clone()).collect()
    };
    assert!(
        hit_names("validateToken").contains(&"validate_token".to_string()),
        "camelCase split"
    );
    assert!(
        hit_names("token auth").contains(&"validate_token".to_string()),
        "path split"
    );
    assert!(
        svc.search(&conn, "a", &opts(None)).is_ok(),
        "single char handled"
    );

    let hits = svc.search(&conn, "validate", &opts(None)).unwrap();
    let by_id = names_by_id(
        &conn,
        &hits.iter().map(|h| h.entity_id.clone()).collect::<Vec<_>>(),
    );
    let score_of = |name: &str| {
        hits.iter()
            .find(|h| by_id[&h.entity_id] == name)
            .map(|h| h.bm25_score)
    };
    let exact = score_of("validate_token").expect("exact-name entity found");
    if let Some(doc_only) = score_of("unrelated") {
        assert!(exact >= doc_only, "name boost beats doc mention");
    }
    let filtered = svc
        .search(&conn, "token", &opts(Some(vec![EntityType::Function])))
        .unwrap();
    for h in &filtered {
        let t: String = conn
            .query_row(
                "SELECT entity_type FROM code_entities WHERE entity_id = ?1",
                [&h.entity_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(t, "Function", "type filter holds");
    }
    let mut slowest = std::time::Duration::ZERO;
    for _ in 0..10 {
        let t0 = Instant::now();
        let _ = svc.search(&conn, "validate token", &opts(None)).unwrap();
        slowest = slowest.max(t0.elapsed());
    }
    eprintln!("checklist slowest BM25 search: {slowest:?}");
    assert!(slowest.as_millis() < 500, "debug-generous latency bound");
}
