#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 4.3 git checkpoint helper tests (guide T12–T14
//! adapted to the loop-mediated design): real temp repositories
//! driven through the `git2` helper in
//! `session::pha::git_checkpoint`.

use std::path::{Path, PathBuf};
use std::process::Command;

use session::pha::git_checkpoint::git_checkpoint;

// ---------- T12–T14: git checkpoint helper ----------

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git command runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn temp_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sim43-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn alpha() -> i32 { 1 }\n").unwrap();
    std::fs::write(dir.join("src/other.rs"), "pub fn other() -> i32 { 0 }\n").unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "t43@example.com"]);
    git(&dir, &["config", "user.name", "T43"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "baseline"]);
    dir
}

#[test]
fn t12_git_checkpoint_creates_commit() {
    let dir = temp_repo("t12");
    std::fs::write(dir.join("src/lib.rs"), "pub fn alpha() -> i32 { 2 }\n").unwrap();
    let msg = "chore(agent-checkpoint): All covering tests pass for crate::alpha — solution frozen\n\nSession: abc12345\nTurn: 5\nNode: crate::alpha\nPEVG: 0.85\nTests: 3/3";
    let hash =
        git_checkpoint(&dir, &["src/lib.rs".to_string()], msg).expect("checkpoint commit created");
    assert_eq!(hash.len(), 40);
    assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    let log = git(&dir, &["log", "-1", "--format=%B"]);
    assert!(log.contains("chore(agent-checkpoint):"), "{log}");
    assert!(log.contains("Session: abc12345"), "{log}");
    assert!(log.contains("Turn: 5"), "{log}");
    assert!(log.contains("Node: crate::alpha"), "{log}");
    assert!(log.contains("PEVG: 0.85"), "{log}");
    assert!(log.contains("Tests: 3/3"), "{log}");
    let shown = git(&dir, &["show", "HEAD:src/lib.rs"]);
    assert!(shown.contains("{ 2 }"), "{shown}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn t13_git_checkpoint_stages_only_listed_files() {
    let dir = temp_repo("t13");
    std::fs::write(dir.join("src/lib.rs"), "pub fn alpha() -> i32 { 2 }\n").unwrap();
    std::fs::write(dir.join("src/other.rs"), "pub fn other() -> i32 { 9 }\n").unwrap();
    let hash = git_checkpoint(
        &dir,
        &["src/lib.rs".to_string()],
        "chore(agent-checkpoint): x",
    )
    .expect("checkpoint commit created");
    let _ = hash;
    let shown_other = git(&dir, &["show", "HEAD:src/other.rs"]);
    assert!(
        shown_other.contains("{ 0 }"),
        "unlisted file not committed: {shown_other}"
    );
    let status = git(&dir, &["status", "--porcelain"]);
    assert!(
        status.contains("src/other.rs"),
        "unlisted edit left dirty: {status}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn t14_git_checkpoint_none_when_tree_unchanged() {
    let dir = temp_repo("t14");
    assert_eq!(
        git_checkpoint(
            &dir,
            &["src/lib.rs".to_string()],
            "chore(agent-checkpoint): x"
        ),
        None
    );
    assert_eq!(
        git_checkpoint(&dir, &[], "chore(agent-checkpoint): x"),
        None
    );
    let _ = std::fs::remove_dir_all(&dir);
}
