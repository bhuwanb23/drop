//! Sub-phase 1.8 GCD tier tests (part 1): guides 1, 2, 3, 4 — tier
//! contents and the Tier-3 budget summary. Extraction/staleness
//! guides (7, 8, 9, 14, 15) live in `gcd_extract_tests.rs`.

#![allow(clippy::unwrap_used, clippy::panic, clippy::too_many_arguments)]

use std::fs;
use std::path::{Path, PathBuf};

use agent_core::db;
use knowledge::extract;
use knowledge::gcd::{GcdBudgets, GcdLayer, GcdResult};
use knowledge::gcd_truncate::approx_tokens;

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "knowledge-gcd-{tag}-{}-{}",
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

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[allow(clippy::too_many_arguments)]
fn ins(
    conn: &rusqlite::Connection,
    id: &str,
    qname: &str,
    ty: &str,
    file: &str,
    ls: i64,
    le: i64,
    lang: &str,
    sig: &str,
    doc: Option<&str>,
    hash: Option<&str>,
) {
    let name = qname.rsplit("::").next().unwrap_or(qname);
    conn.execute(
        "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
             file_path, line_start, line_end, language, signature, body_hash,
             doc_comment, indexed_at, git_commit)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1700000000, 'test')",
        rusqlite::params![id, name, qname, ty, file, ls, le, lang, sig, hash, doc],
    )
    .unwrap();
}

fn layer(dir: &Path) -> GcdLayer {
    GcdLayer::new(
        dir.to_path_buf(),
        None,
        GcdBudgets {
            signature: 50,
            body: 500,
            file: 5000,
            slot: 2000,
        },
    )
}

/// Guide 1: Tier 1 completeness — all signature fields present, no
/// body/doc_comment in the JSON representation, community name joined.
#[test]
fn guide1_tier1_completeness() {
    let dir = temp_project("g1");
    let conn = db::open(&dir.join("index.db")).unwrap();
    conn.execute(
        "INSERT INTO communities (community_id, name, entity_count, git_commit, detected_at)
         VALUES (2, 'auth-token', 4, 'test', 0)",
        [],
    )
    .unwrap();
    ins(
        &conn,
        "e1",
        "auth::token::validate",
        "Function",
        "src/token.rs",
        42,
        67,
        "rust",
        "pub fn validate(token: &str) -> bool",
        Some("Validates."),
        None,
    );
    conn.execute(
        "UPDATE code_entities SET community_id = 2, is_public = 0 WHERE entity_id = 'e1'",
        [],
    )
    .unwrap();

    let gcd = layer(&dir);
    let delivery = gcd.tier1(&conn, "e1").unwrap();
    let value = serde_json::to_value(&delivery.payload).unwrap();
    assert_eq!(value["tier"], 1);
    assert_eq!(value["entity_id"], "e1");
    assert_eq!(value["name"], "validate");
    assert_eq!(value["qualified_name"], "auth::token::validate");
    assert_eq!(value["entity_type"], "Function");
    assert_eq!(value["file_path"], "src/token.rs");
    assert_eq!(value["line_start"], 42);
    assert_eq!(value["line_end"], 67);
    assert_eq!(value["language"], "rust");
    assert_eq!(value["is_test"], false);
    assert_eq!(value["is_public"], false);
    assert_eq!(value["community_id"], 2);
    assert_eq!(value["community_name"], "auth-token");
    assert!(value.get("body").is_none(), "Tier 1 must not carry a body");
    assert!(
        value.get("doc_comment").is_none(),
        "Tier 1 must not carry doc_comment"
    );
}

/// Guide 2: Tier 2 body extraction with matching hash → not stale,
/// body spans exactly the entity's lines.
#[test]
fn guide2_tier2_body_extraction() {
    let dir = temp_project("g2");
    let body_lines = "pub fn validate(token: &str) -> bool {\n    !token.is_empty()\n}";
    write(
        &dir,
        "src/token.rs",
        &format!("// header\n{body_lines}\n// footer\n"),
    );
    let conn = db::open(&dir.join("index.db")).unwrap();
    ins(
        &conn,
        "e1",
        "token::validate",
        "Function",
        "src/token.rs",
        2,
        4,
        "rust",
        "pub fn validate(token: &str) -> bool",
        Some("Validates a token."),
        Some(&extract::body_hash(body_lines)),
    );

    let gcd = layer(&dir);
    let delivery = gcd.tier2(&conn, "e1").unwrap();
    match &delivery.payload {
        GcdResult::Body(body) => {
            assert_eq!(body.tier, 2);
            assert_eq!(body.body.as_deref(), Some(body_lines));
            assert_eq!(body.doc_comment.as_deref(), Some("Validates a token."));
            assert!(!body.body_stale);
            assert!(!body.body_hash_mismatch);
            let fields = body
                .fields
                .as_ref()
                .expect("full Tier 2 carries signature fields");
            assert_eq!(fields.signature, "pub fn validate(token: &str) -> bool");
        }
        other => panic!("expected Body, got {other:?}"),
    }
}

/// Guide 3: Tier 3 under budget → full content + Tier-1 entity list.
#[test]
fn guide3_tier3_full_file() {
    let dir = temp_project("g3");
    let content = "pub fn a() {}\npub fn b() {}\n";
    write(&dir, "src/lib.rs", content);
    let conn = db::open(&dir.join("index.db")).unwrap();
    ins(
        &conn,
        "ea",
        "m::a",
        "Function",
        "src/lib.rs",
        1,
        1,
        "rust",
        "pub fn a()",
        None,
        None,
    );
    ins(
        &conn,
        "eb",
        "m::b",
        "Function",
        "src/lib.rs",
        2,
        2,
        "rust",
        "pub fn b()",
        None,
        None,
    );

    let gcd = layer(&dir);
    let delivery = gcd.tier3(&conn, "src/lib.rs", false, None).unwrap();
    match &delivery.payload {
        GcdResult::File(file) => {
            assert_eq!(file.tier, 3);
            assert_eq!(file.content_type, "full");
            assert_eq!(file.content, content);
            assert_eq!(file.total_lines, 2);
            assert_eq!(file.language, "rust");
            assert_eq!(file.entities.len(), 2);
            assert_eq!(file.entities[0].signature, "pub fn a()");
            assert_eq!(file.entities[0].tier, 1);
        }
        other => panic!("expected File, got {other:?}"),
    }
}

/// Guide 4: Tier 3 over budget → structured summary under budget.
#[test]
fn guide4_tier3_summary_large_file() {
    let dir = temp_project("g4");
    let mut content = String::from("// generated header\n");
    for i in 0..997 {
        content.push_str(&format!(
            "// filler line {i} with some text to burn budget\n"
        ));
    }
    content.push_str("pub fn tail() {}\n");
    write(&dir, "src/big.rs", &content);
    let conn = db::open(&dir.join("index.db")).unwrap();
    ins(
        &conn,
        "et",
        "big::tail",
        "Function",
        "src/big.rs",
        999,
        999,
        "rust",
        "pub fn tail()",
        None,
        None,
    );

    let gcd = layer(&dir);
    let delivery = gcd.tier3(&conn, "src/big.rs", false, None).unwrap();
    match &delivery.payload {
        GcdResult::File(file) => {
            assert_eq!(file.content_type, "summary");
            assert_eq!(file.total_lines, 999);
            assert!(
                file.content.starts_with("// generated header"),
                "first 50 lines present"
            );
            assert!(file.content.contains("pub fn tail()"), "signatures listed");
            assert!(
                file.content
                    .contains("// File has 999 lines and 1 entities. Use line ranges"),
                "summary note present: {}",
                file.content.lines().last().unwrap_or("")
            );
            assert!(
                approx_tokens(&file.content) <= 5000,
                "summary tokens {}",
                approx_tokens(&file.content)
            );
        }
        other => panic!("expected File, got {other:?}"),
    }
}
