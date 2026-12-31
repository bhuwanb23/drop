#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]
//! Sub-phase 3.10 regression: the canonical first run end-to-end on a
//! real local Ollama model (ORIENT → PLAN → EXECUTE → VERIFY), against
//! the `tests/fixtures/phase3_fixture` repo copied to a temp dir.
//!
//! IGNORED by default: it drives a real LLM for minutes and depends on
//! the locally pulled model. Run explicitly:
//!   cargo test -p agent-cli --test phase3_regression_tests -- --ignored --nocapture
//!
//! Prerequisites: Ollama serving locally with `mimo-v2.6:9b` pulled,
//! `git` and `cargo` on PATH. The temp copy's `.agent/config.toml`
//! pins all tiers to that model, raises the budget buckets, and
//! allows tier-2 confirmations in CI mode (the calibration recipe
//! established during 3.10 first-run validation). A fresh run that
//! HALTS on the (validated-maximum) Simple budget is completed via
//! the supported resume-with-override path.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TASK: &str = "add a greet function to src/lib.rs that takes a name parameter and returns a greeting string like 'Hello, {name}!'";

const CONFIG_TOML: &str = "\
[ollama]\n\
tier1_model = \"mimo-v2.6:9b\"\n\
tier2_model = \"mimo-v2.6:9b\"\n\
tier3_model = \"mimo-v2.6:9b\"\n\
\n\
[budget]\n\
simple_task_tokens = 50000\n\
moderate_task_tokens = 100000\n\
complex_task_tokens = 200000\n\
max_task_tokens = 500000\n\
\n\
[security]\n\
ci_mode_tier2_default = \"allow\"\n";

fn fixture_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/phase3_fixture")
}

/// Run a command in `cwd` with a hard timeout; returns
/// (exit_code, tail_of_combined_output). Panics on spawn failure or
/// timeout (killing the child first).
fn run_timed(program: &str, args: &[&str], cwd: &Path, timeout: Duration) -> (i32, String) {
    let tag = format!(
        "phase3reg_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let out_path = cwd.join(format!(".{tag}.out"));
    let err_path = cwd.join(format!(".{tag}.err"));
    let out_file = fs::File::create(&out_path).unwrap();
    let err_file = fs::File::create(&err_path).unwrap();
    let mut child = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .env_remove("AGENT_PROJECT_ROOT")
        .env_remove("AGENT_SMOKE_ROOT")
        .env_remove("AGENT_SMOKE_OUT")
        .stdin(Stdio::null())
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::from(err_file))
        .spawn()
        .unwrap_or_else(|e| panic!("failed to spawn {program} {args:?}: {e}"));
    let deadline = Instant::now() + timeout;
    let code = loop {
        match child.try_wait().unwrap() {
            Some(status) => break status.code().unwrap_or(-1),
            None => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!(
                        "{program} {args:?} timed out after {timeout:?}; stdout tail:\n{}",
                        tail(&out_path, 3000)
                    );
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    };
    let combined = format!(
        "{}\n--- stderr ---\n{}",
        tail(&out_path, 4000),
        tail(&err_path, 2000)
    );
    let _ = fs::remove_file(&out_path);
    let _ = fs::remove_file(&err_path);
    (code, combined)
}

fn tail(path: &Path, max_chars: usize) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    if text.len() <= max_chars {
        text
    } else {
        text[text.len() - max_chars..].to_string()
    }
}

fn run_ok(program: &str, args: &[&str], cwd: &Path, timeout: Duration) {
    let (code, output) = run_timed(program, args, cwd, timeout);
    assert_eq!(code, 0, "{program} {args:?} exited {code}:\n{output}");
}

#[test]
#[ignore = "live-LLM first-run regression; requires local Ollama with mimo-v2.6:9b (minutes-long)"]
fn phase3_regression_canonical_first_run() {
    let agent = env!("CARGO_BIN_EXE_agent");
    let unique = format!(
        "phase3_regression_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let tmp = std::env::temp_dir().join(unique);
    let _ = fs::remove_dir_all(&tmp);
    for sub in ["src", "tests", ".agent"] {
        fs::create_dir_all(tmp.join(sub)).unwrap();
    }
    let src = fixture_src();
    for rel in [
        "Cargo.toml",
        "src/lib.rs",
        "src/validation.rs",
        "src/main.rs",
        "tests/integration_test.rs",
    ] {
        fs::copy(src.join(rel), tmp.join(rel)).unwrap_or_else(|e| panic!("copy {rel}: {e}"));
    }
    fs::write(tmp.join(".agent/config.toml"), CONFIG_TOML).unwrap();

    // Fresh git repo in the temp copy (plan adaptation: fixture files
    // live in the agent repo, runs copy out + git init here).
    run_ok("git", &["init", "-q"], &tmp, Duration::from_secs(60));
    run_ok("git", &["add", "-A"], &tmp, Duration::from_secs(60));
    run_ok(
        "git",
        &[
            "-c",
            "user.email=fixture@local",
            "-c",
            "user.name=Fixture",
            "commit",
            "-qm",
            "fixture initial",
        ],
        &tmp,
        Duration::from_secs(60),
    );

    // Index, then the canonical headless run.
    run_ok(
        agent,
        &["index", "rebuild", "--ci"],
        &tmp,
        Duration::from_secs(300),
    );
    let (code, output) = run_timed(
        agent,
        &["run", "--ci", TASK],
        &tmp,
        Duration::from_secs(900),
    );
    match code {
        0 => {}
        // Budget HALT after EXECUTE (local 9B token burn exceeds the
        // validated Simple-bucket ceiling): complete via resume.
        3 => {
            let (rcode, rout) = run_timed(
                agent,
                &[
                    "session",
                    "resume",
                    "last",
                    "--ci",
                    "--force",
                    "--budget-override",
                    "400000",
                ],
                &tmp,
                Duration::from_secs(900),
            );
            assert_eq!(
                rcode, 0,
                "resume exited {rcode}:\n{rout}\n--- run ---\n{output}"
            );
        }
        other => panic!("agent run exited {other}:\n{output}"),
    }

    // greet landed in src/lib.rs.
    let lib_rs = fs::read_to_string(tmp.join("src/lib.rs")).unwrap();
    assert!(lib_rs.contains("fn greet"), "no greet in lib.rs:\n{lib_rs}");

    // The fixture still builds and its tests pass.
    run_ok("cargo", &["test"], &tmp, Duration::from_secs(600));

    // Latest session row is COMPLETED.
    let db_path = tmp.join(".agent/agent.db");
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let status: String = conn
        .query_row(
            "SELECT status FROM sessions ORDER BY created_at DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(status, "COMPLETED", "latest session status is {status}");

    let _ = fs::remove_dir_all(&tmp);
}
