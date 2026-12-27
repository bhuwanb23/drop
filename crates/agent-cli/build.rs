use std::process::Command;

fn git(args: &[&str], fallback: &str) -> String {
    Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn main() {
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!(
        "cargo:rustc-env=AGENT_GIT_COMMIT={}",
        git(&["rev-parse", "--short", "HEAD"], "unknown")
    );
    println!(
        "cargo:rustc-env=AGENT_BUILD_DATE={}",
        git(&["show", "-s", "--format=%cs", "HEAD"], "unknown")
    );
}
