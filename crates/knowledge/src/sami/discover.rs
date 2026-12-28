//! Migration file discovery (sub-phase 1.10): framework detection
//! in guide priority order (Prisma → Alembic → Flyway → Liquibase
//! → Rails → Django → Diesel → TypeORM → raw SQL), each pass
//! claiming files so later frameworks never re-claim them. Own
//! recursive walk (the code walker has no SQL language).

use super::{Framework, MigrationFileRecord};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const EXCLUDED_DIRS: [&str; 8] = [
    ".git",
    ".agent",
    ".hg",
    ".svn",
    "target",
    "node_modules",
    ".venv",
    "__pycache__",
];

/// Discover every migration file under `root`, sorted by
/// `(version_order, relative_path)` (topological ordering happens
/// in the composer; this is the tiebreaker order).
pub fn discover(root: &Path) -> Vec<MigrationFileRecord> {
    let files = collect_files(root);
    let mut claimed: HashSet<PathBuf> = HashSet::new();
    let mut out: Vec<MigrationFileRecord> = Vec::new();
    super::frameworks::discover_prisma(root, &files, &mut claimed, &mut out);
    super::frameworks::discover_alembic(root, &files, &mut claimed, &mut out);
    super::frameworks::discover_flyway(root, &files, &mut claimed, &mut out);
    super::frameworks::discover_liquibase(root, &files, &mut claimed, &mut out);
    super::frameworks::discover_rails(root, &files, &mut claimed, &mut out);
    super::frameworks::discover_django(root, &files, &mut claimed, &mut out);
    super::frameworks_more::discover_diesel(root, &files, &mut claimed, &mut out);
    super::frameworks_more::discover_typeorm(root, &files, &mut claimed, &mut out);
    super::frameworks_more::discover_raw_sql(root, &files, &mut claimed, &mut out);
    out.sort_by(|a, b| {
        a.version_order
            .cmp(&b.version_order)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });
    out
}

fn collect_files(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let excluded = entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| EXCLUDED_DIRS.contains(&n));
                if !excluded {
                    stack.push(path);
                }
            } else if path.is_file() {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_path_buf());
                }
            }
        }
    }
    out.sort();
    out
}

pub(super) fn rel_str(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

pub(super) fn file_name(rel: &Path) -> String {
    rel.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

pub(super) fn stem(rel: &Path) -> String {
    rel.file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

pub(super) fn components(rel: &Path) -> Vec<String> {
    rel.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(os) => Some(os.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

fn modified_secs(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

pub(super) fn read_lossy(path: &Path) -> String {
    std::fs::read(path).map_or_else(
        |_| String::new(),
        |b| String::from_utf8_lossy(&b).into_owned(),
    )
}

/// Leading run of ASCII digits (`0001_initial` → `1`, timestamps →
/// the full integer; 14-digit stamps fit i64 comfortably).
pub(super) fn leading_int(s: &str) -> Option<i64> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// `20240115143022` (underscores stripped) → itself; else None.
pub(super) fn timestamp_order(s: &str) -> Option<i64> {
    let stripped: String = s.chars().filter(|c| *c != '_').collect();
    if stripped.is_empty() || !stripped.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    stripped.parse().ok()
}

/// Flyway semantic `1.2.3` → `1_002_003`; `1.10.0` → `1_010_000`.
pub(super) fn semantic_order(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() > 3 || parts.is_empty() {
        return None;
    }
    let mut nums = [0i64; 3];
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        nums[i] = part.parse().ok()?;
    }
    Some(nums[0] * 1_000_000 + nums[1] * 1_000 + nums[2])
}

/// Unified version ordering: timestamp → semantic → leading int →
/// Alembic-style mtime fallback.
fn version_order(version: &str, framework: Framework, modified: i64) -> i64 {
    if let Some(v) = timestamp_order(version) {
        return v;
    }
    if let Some(v) = semantic_order(version) {
        return v;
    }
    if let Some(v) = leading_int(version) {
        return v;
    }
    if framework == Framework::Alembic {
        return modified;
    }
    0
}

pub(super) fn record(
    root: &Path,
    rel: &Path,
    framework: Framework,
    version_string: String,
    is_up: bool,
    is_down: bool,
    predecessors: Vec<String>,
) -> MigrationFileRecord {
    let abs = root.join(rel);
    let modified = modified_secs(&abs);
    let order = version_order(&version_string, framework, modified);
    MigrationFileRecord {
        checksum: std::fs::read(&abs)
            .map_or_else(|_| String::new(), |b| crate::detector::file_hash(&b)),
        file_path: abs,
        relative_path: rel_str(rel),
        framework,
        version_string,
        version_order: order,
        is_up,
        is_down,
        predecessors,
        modified_secs: modified,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::SystemTime;

    fn fixture(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "agent-sami-disc-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(root.join("myapp/migrations")).unwrap();
        root
    }

    /// Guide 1: Django fixture discovery — both files, orders 1/2,
    /// framework Django, predecessor wiring, `__init__.py` excluded.
    #[test]
    fn discovers_django_migrations_in_order() {
        let root = fixture("g1");
        fs::write(root.join("myapp/migrations/__init__.py"), "").unwrap();
        fs::write(
            root.join("myapp/migrations/0001_initial.py"),
            "dependencies = []\n",
        )
        .unwrap();
        fs::write(
            root.join("myapp/migrations/0002_add_email.py"),
            "dependencies = [('myapp', '0001_initial')]\n",
        )
        .unwrap();
        let found = discover(&root);
        assert_eq!(found.len(), 2, "got {found:?}");
        assert_eq!(found[0].framework, Framework::Django);
        assert_eq!(found[0].version_string, "0001_initial");
        assert_eq!(found[0].version_order, 1);
        assert!(found[0].is_up && !found[0].is_down);
        assert_eq!(found[1].version_order, 2);
        assert_eq!(found[1].predecessors, vec!["0001_initial".to_string()]);
        assert!(!found[0].checksum.is_empty());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn version_order_normalization_rules() {
        assert_eq!(timestamp_order("2024_01_15_143022"), Some(20240115143022));
        assert_eq!(leading_int("0001_initial"), Some(1));
        assert_eq!(semantic_order("1.2.3"), Some(1_002_003));
        assert_eq!(semantic_order("1.10.0"), Some(1_010_000));
        assert_eq!(semantic_order("a1b2"), None);
        assert_eq!(version_order("a1b2c3", Framework::Alembic, 777), 777);
    }
}
