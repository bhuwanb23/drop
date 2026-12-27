//! Sub-phase 1.8 GCD extraction/staleness tests (part 2): guides 7
//! (Rust attributes), 8 (Python decorators), 9 (stale detection),
//! 14 (Tier-3 line range), 15 (Go interface bodyless).

#![allow(clippy::unwrap_used, clippy::panic, clippy::too_many_arguments)]

use std::fs;
use std::path::{Path, PathBuf};

use agent_core::db;
use knowledge::extract;
use knowledge::gcd::{GcdBudgets, GcdLayer, GcdResult};

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "knowledge-gcd-x-{tag}-{}-{}",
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

/// Guide 7: Rust attribute/doc context lines are included in Tier 2.
#[test]
fn guide7_rust_attributes_included() {
    let dir = temp_project("g7");
    let src = "/// Validates a JWT token.\n#[instrument(level = \"debug\")]\n#[allow(dead_code)]\npub fn validate(token: &str) -> bool {\n    true\n}\n";
    write(&dir, "src/token.rs", src);
    let conn = db::open(&dir.join("index.db")).unwrap();
    ins(
        &conn,
        "e1",
        "token::validate",
        "Function",
        "src/token.rs",
        4,
        6,
        "rust",
        "pub fn validate(token: &str) -> bool",
        None,
        Some(&extract::body_hash(
            "pub fn validate(token: &str) -> bool {\n    true\n}",
        )),
    );
    let gcd = layer(&dir);
    let delivery = gcd.tier2(&conn, "e1").unwrap();
    match &delivery.payload {
        GcdResult::Body(body) => {
            let text = body.body.as_deref().expect("body present");
            assert!(
                text.starts_with("/// Validates a JWT token."),
                "starts at doc comment: {text}"
            );
            assert!(text.contains("#[instrument(level = \"debug\")]"), "{text}");
            assert!(text.contains("#[allow(dead_code)]"), "{text}");
        }
        other => panic!("expected Body, got {other:?}"),
    }
}

/// Guide 8: Python decorators are included in Tier 2.
#[test]
fn guide8_python_decorators_included() {
    let dir = temp_project("g8");
    let src =
        "@pytest.mark.parametrize(\"case\", [1, 2])\n@staticmethod\ndef helper(case):\n    return case\n";
    write(&dir, "src/helpers.py", src);
    let conn = db::open(&dir.join("index.db")).unwrap();
    ins(
        &conn,
        "e1",
        "helpers.helper",
        "Function",
        "src/helpers.py",
        3,
        4,
        "python",
        "def helper(case):",
        None,
        Some(&extract::body_hash("def helper(case):\n    return case")),
    );
    let gcd = layer(&dir);
    let delivery = gcd.tier2(&conn, "e1").unwrap();
    match &delivery.payload {
        GcdResult::Body(body) => {
            let text = body.body.as_deref().expect("body present");
            assert!(text.starts_with("@pytest.mark.parametrize"), "{text}");
            assert!(text.contains("@staticmethod"), "{text}");
        }
        other => panic!("expected Body, got {other:?}"),
    }
}

/// Guide 9: hash mismatch → current content still delivered, stale flags set.
#[test]
fn guide9_stale_detection() {
    let dir = temp_project("g9");
    write(
        &dir,
        "src/token.rs",
        "pub fn validate() -> bool {\n    false // changed\n}\n",
    );
    let conn = db::open(&dir.join("index.db")).unwrap();
    ins(
        &conn,
        "e1",
        "token::validate",
        "Function",
        "src/token.rs",
        1,
        3,
        "rust",
        "pub fn validate() -> bool",
        None,
        Some("deadbeef-not-the-hash"),
    );
    let gcd = layer(&dir);
    let delivery = gcd.tier2(&conn, "e1").unwrap();
    match &delivery.payload {
        GcdResult::Body(body) => {
            assert!(body.body_stale);
            assert!(body.body_hash_mismatch);
            assert!(
                body.body
                    .as_deref()
                    .unwrap_or_default()
                    .contains("false // changed"),
                "current file content delivered"
            );
        }
        other => panic!("expected Body, got {other:?}"),
    }
}

/// Guide 14: get_file line range bypasses budget, exact lines only.
#[test]
fn guide14_tier3_line_range() {
    let dir = temp_project("g14");
    let content: String = (1..=100).map(|i| format!("line-{i}\n")).collect();
    write(&dir, "src/auth/token.rs", &content);
    let conn = db::open(&dir.join("index.db")).unwrap();
    ins(
        &conn,
        "e1",
        "auth::token::validate",
        "Function",
        "src/auth/token.rs",
        42,
        67,
        "rust",
        "pub fn validate()",
        None,
        None,
    );

    let gcd = layer(&dir);
    let delivery = gcd
        .tier3(&conn, "src/auth/token.rs", false, Some((42, 67)))
        .unwrap();
    match &delivery.payload {
        GcdResult::File(file) => {
            assert_eq!(file.content_type, "lines:42-67");
            let lines: Vec<&str> = file.content.lines().collect();
            assert_eq!(lines.len(), 26);
            assert_eq!(lines[0], "line-42");
            assert_eq!(lines[25], "line-67");
        }
        other => panic!("expected File, got {other:?}"),
    }
}

/// Guide 15: Go interface at Tier 2 → bodyless note, no body.
#[test]
fn guide15_go_interface_bodyless() {
    let dir = temp_project("g15");
    write(
        &dir,
        "main.go",
        "package main\n\ntype Store interface {\n\tGet(key string) string\n}\n",
    );
    let conn = db::open(&dir.join("index.db")).unwrap();
    ins(
        &conn,
        "e1",
        "main.Store",
        "Interface",
        "main.go",
        3,
        5,
        "go",
        "type Store interface",
        None,
        None,
    );
    let gcd = layer(&dir);
    let delivery = gcd.tier2(&conn, "e1").unwrap();
    match &delivery.payload {
        GcdResult::Body(body) => {
            assert!(body.body.is_none(), "interface has no body");
            assert_eq!(
                body.body_note.as_deref(),
                Some("Interface definitions have no body in Go")
            );
            assert!(body.fields.is_some(), "Tier-1-equivalent fields present");
        }
        other => panic!("expected Body, got {other:?}"),
    }
}
