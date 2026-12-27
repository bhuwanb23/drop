//! File walker (sub-phase 1.2): discovers source files under a project
//! root, respecting ignore rules via the `ignore` crate, always excluding
//! build/dependency directories via overrides, and classifying by language.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Component, Path, PathBuf};

use agent_core::types::Language;
use ignore::overrides::OverrideBuilder;
use ignore::WalkBuilder;

/// One discovered source file. Bytes are read later (by the coordinator's
/// detector/workers) so the walker only pays for metadata + a first-line peek.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkItem {
    /// Path relative to the project root.
    pub rel_path: PathBuf,
    pub language: Language,
}

/// Skip accounting for one walk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WalkStats {
    pub skipped_unsupported: u32,
    pub skipped_lockfile: u32,
    pub skipped_large: u32,
    pub skipped_empty: u32,
    pub skipped_generated: u32,
}

/// Directories always excluded, even if no ignore file mentions them.
const ALWAYS_EXCLUDED: &[&str] = &[
    "!target/",
    "!node_modules/",
    "!.git/",
    "!vendor/",
    "!dist/",
    "!build/",
    "!.agent/",
    "!__pycache__/",
    "!.mypy_cache/",
    "!.pytest_cache/",
    "!coverage/",
    "!lcov-report/",
];

const LOCKFILES: &[&str] = &[
    "Cargo.lock",
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "uv.lock",
    "poetry.lock",
    "go.sum",
    "Gemfile.lock",
    "composer.lock",
    "pdm.lock",
    "Package.resolved",
    ".terraform.lock.hcl",
];

const GENERATED_MARKERS: &[&str] = &[
    "DO NOT EDIT",
    "auto-generated",
    "@generated",
    "Code generated",
];
const GENERATED_DIRS: &[&str] = &["generated", "gen", "pb"];

fn builder(root: &Path) -> WalkBuilder {
    let mut walk = WalkBuilder::new(root);
    walk.hidden(false)
        .git_ignore(true)
        .git_global(true)
        .ignore(true)
        .parents(true)
        .follow_links(false)
        .require_git(false);
    let mut overrides = OverrideBuilder::new(root);
    for glob in ALWAYS_EXCLUDED {
        if let Err(e) = overrides.add(glob) {
            log::debug!("walker: bad override glob {glob}: {e}");
        }
    }
    if let Ok(built) = overrides.build() {
        walk.overrides(built);
    }
    walk
}

fn in_generated_dir(rel: &Path) -> bool {
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str().map(str::to_string),
            _ => None,
        })
        .collect();
    if parts.iter().any(|p| GENERATED_DIRS.contains(&p.as_str())) {
        return true;
    }
    parts
        .windows(2)
        .any(|w| w[0] == "migrations" && w[1] == "auto")
}

/// First line (up to 8 KiB) of `path`, for generated-file heuristics.
fn first_line(path: &Path) -> String {
    let Ok(file) = File::open(path) else {
        return String::new();
    };
    let mut reader = BufReader::with_capacity(8192, file);
    let mut line = String::new();
    let _ = reader.read_line(&mut line);
    line
}

/// Walk `root`, returning source files + skip counters. Never errors:
/// unreadable entries are logged at debug level and skipped.
pub fn walk(root: &Path) -> (Vec<WalkItem>, WalkStats) {
    let mut items = Vec::new();
    let mut stats = WalkStats::default();
    for entry in builder(root).build() {
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let rel = rel.to_path_buf();
        let Some(file_name) = rel.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if LOCKFILES.contains(&file_name) {
            stats.skipped_lockfile += 1;
            continue;
        }
        let language = rel
            .extension()
            .and_then(|e| e.to_str())
            .map_or(Language::Unknown, Language::from_extension);
        if language == Language::Unknown {
            stats.skipped_unsupported += 1;
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() == 0 {
            stats.skipped_empty += 1;
            continue;
        }
        if meta.len() > 10 * 1024 * 1024 {
            stats.skipped_large += 1;
            continue;
        }
        if in_generated_dir(&rel) {
            stats.skipped_generated += 1;
            continue;
        }
        let head = first_line(entry.path());
        if GENERATED_MARKERS.iter().any(|m| head.contains(m)) {
            stats.skipped_generated += 1;
            continue;
        }
        if language == Language::JavaScript
            && head.trim_end_matches(['\r', '\n']).chars().count() > 2000
        {
            stats.skipped_generated += 1;
            continue;
        }
        items.push(WalkItem {
            rel_path: rel,
            language,
        });
    }
    (items, stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "knowledge-walker-{tag}-{}-{}",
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

    fn names(items: &[WalkItem]) -> Vec<String> {
        let mut v: Vec<String> = items
            .iter()
            .map(|i| i.rel_path.to_string_lossy().replace('\\', "/"))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn walker_respects_gitignore() {
        let dir = temp_project("gitignore");
        write(&dir, ".gitignore", "ignored/\n");
        write(&dir, "src/main.rs", "fn main() {}");
        write(&dir, "ignored/skip.rs", "fn skip() {}");
        let (items, _) = walk(&dir);
        assert_eq!(names(&items), vec!["src/main.rs".to_string()]);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn walker_excludes_lockfiles_and_target() {
        let dir = temp_project("lock");
        write(&dir, "Cargo.lock", "version = 3");
        write(&dir, "package-lock.json", "{}");
        write(&dir, "target/debug/build/out.rs", "fn generated() {}");
        write(&dir, "src/lib.rs", "pub fn f() {}");
        let (items, stats) = walk(&dir);
        assert_eq!(names(&items), vec!["src/lib.rs".to_string()]);
        assert_eq!(stats.skipped_lockfile, 2);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn walker_classifies_languages() {
        let dir = temp_project("classify");
        write(&dir, "main.rs", "");
        write(&dir, "app.py", "x = 1");
        write(&dir, "index.ts", "export const x = 1;");
        write(&dir, "main.go", "package main");
        write(&dir, "Main.java", "class Main {}");
        write(&dir, "notes.txt", "hello");
        let (items, stats) = walk(&dir);
        assert_eq!(stats.skipped_empty, 1, "empty main.rs");
        assert_eq!(stats.skipped_unsupported, 1, "notes.txt");
        let langs: Vec<Language> = items.iter().map(|i| i.language).collect();
        assert!(langs.contains(&Language::Python));
        assert!(langs.contains(&Language::TypeScript));
        assert!(langs.contains(&Language::Go));
        assert!(langs.contains(&Language::Java));
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn walker_skips_large_and_generated() {
        let dir = temp_project("large");
        let big = vec![b'a'; 11 * 1024 * 1024];
        fs::write(dir.join("big.rs"), big).unwrap();
        write(&dir, "gen/mod.rs", "pub fn g() {}");
        write(
            &dir,
            "src/genfile.rs",
            "// Code generated by tool. DO NOT EDIT.\npub fn g() {}",
        );
        write(&dir, "src/ok.rs", "pub fn ok() {}");
        let (items, stats) = walk(&dir);
        assert_eq!(names(&items), vec!["src/ok.rs".to_string()]);
        assert_eq!(stats.skipped_large, 1);
        assert_eq!(stats.skipped_generated, 2, "gen/ dir + marker header");
        fs::remove_dir_all(dir).ok();
    }
}
