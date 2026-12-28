//! Diesel/TypeORM/raw-SQL migration scanners (split from
//! frameworks.rs to keep every file <= 400 lines).

use super::discover::{components, file_name, record, stem};
use super::{Framework, MigrationFileRecord};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

type Out = Vec<MigrationFileRecord>;

pub(super) fn discover_diesel(
    root: &Path,
    files: &[PathBuf],
    claimed: &mut HashSet<PathBuf>,
    out: &mut Out,
) {
    for rel in files {
        if claimed.contains(rel) {
            continue;
        }
        let name = file_name(rel);
        if name != "up.sql" && name != "down.sql" {
            continue;
        }
        let comps = components(rel);
        let Some(pos) = comps.iter().position(|c| c == "migrations") else {
            continue;
        };
        if pos + 2 != comps.len() - 1 {
            continue;
        }
        let version = comps[pos + 1].clone();
        claimed.insert(rel.clone());
        out.push(record(
            root,
            rel,
            Framework::Diesel,
            version,
            name == "up.sql",
            name == "down.sql",
            Vec::new(),
        ));
    }
}

pub(super) fn discover_typeorm(
    root: &Path,
    files: &[PathBuf],
    claimed: &mut HashSet<PathBuf>,
    out: &mut Out,
) {
    for rel in files {
        if claimed.contains(rel) {
            continue;
        }
        let name = file_name(rel).to_lowercase();
        if !name.contains("migration") || !(name.ends_with(".ts") || name.ends_with(".js")) {
            continue;
        }
        let comps = components(rel);
        if !comps.iter().any(|c| c == "src" || c == "migrations") {
            continue;
        }
        claimed.insert(rel.clone());
        out.push(record(
            root,
            rel,
            Framework::TypeOrm,
            stem(rel),
            true,
            false,
            Vec::new(),
        ));
    }
}

pub(super) fn discover_raw_sql(
    root: &Path,
    files: &[PathBuf],
    claimed: &mut HashSet<PathBuf>,
    out: &mut Out,
) {
    for rel in files {
        if claimed.contains(rel) || !file_name(rel).ends_with(".sql") {
            continue;
        }
        let comps = components(rel);
        let in_migration_dir = comps
            .iter()
            .any(|c| c == "migrations" || c == "migration" || c == "schema");
        // `db/schema.sql` named-dump convention at any depth
        // (e.g. this repo's crates/agent-core/src/db/schema.sql).
        let is_named_dump = file_name(rel) == "schema.sql"
            && rel
                .parent()
                .and_then(|p| p.file_name())
                .is_some_and(|n| n == "db");
        if !in_migration_dir && !is_named_dump {
            continue;
        }
        claimed.insert(rel.clone());
        out.push(record(
            root,
            rel,
            Framework::RawSql,
            stem(rel),
            true,
            false,
            Vec::new(),
        ));
    }
}
