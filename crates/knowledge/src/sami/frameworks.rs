//! Framework-specific migration scanners (split from discover.rs
//! for the <=400-line rule). Each pass claims its files in
//! `claimed` so lower-priority frameworks never re-claim them.

use super::discover::{
    components, file_name, leading_int, read_lossy, record, semantic_order, stem, timestamp_order,
};
use super::{Framework, MigrationFileRecord};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// All `'...'`/`"..."` literals in order (escapes not honoured —
/// sufficient for dependency/revision line scraping).
fn quoted_strings(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\'' || c == '"' {
            let mut cur = String::new();
            for nc in chars.by_ref() {
                if nc == c {
                    break;
                }
                cur.push(nc);
            }
            out.push(cur);
        }
    }
    out
}

/// First quoted value assigned to `key` at line start:
/// `down_revision = 'abc'` → `abc`.
fn py_assign(content: &str, key: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix(key) {
            if let Some(rest) = rest.trim_start().strip_prefix('=') {
                return quoted_strings(rest).into_iter().next();
            }
        }
    }
    None
}

/// Django `dependencies = [('app', '0001_initial'), …]` → the
/// migration-name element of each tuple.
fn django_dependencies(content: &str) -> Vec<String> {
    let Some(start) = content.find("dependencies") else {
        return Vec::new();
    };
    let slice = &content[start..];
    let end = slice.find(']').unwrap_or(slice.len());
    let strings = quoted_strings(&slice[..end]);
    strings.into_iter().skip(1).step_by(2).collect()
}

type Out = Vec<MigrationFileRecord>;

pub(super) fn discover_prisma(
    root: &Path,
    files: &[PathBuf],
    claimed: &mut HashSet<PathBuf>,
    out: &mut Out,
) {
    for rel in files {
        if claimed.contains(rel) || file_name(rel) != "migration.sql" {
            continue;
        }
        let comps = components(rel);
        let prisma_at = comps.iter().position(|c| c == "prisma");
        let is_prisma = prisma_at.is_some_and(|i| {
            comps.get(i + 1).is_some_and(|c| c == "migrations") && comps.len() >= i + 4
        });
        if is_prisma {
            let version = rel
                .parent()
                .and_then(|p| p.file_name())
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            claimed.insert(rel.clone());
            out.push(record(
                root,
                rel,
                Framework::Prisma,
                version,
                true,
                false,
                Vec::new(),
            ));
        }
    }
}

pub(super) fn discover_alembic(
    root: &Path,
    files: &[PathBuf],
    claimed: &mut HashSet<PathBuf>,
    out: &mut Out,
) {
    let ini = files
        .iter()
        .filter(|f| file_name(f) == "alembic.ini")
        .min_by_key(|f| components(f).len());
    let Some(ini) = ini else { return };
    let ini_dir = ini.parent().map(Path::to_path_buf).unwrap_or_default();
    let content = read_lossy(&root.join(ini));
    let script_location =
        py_assign(&content, "script_location").unwrap_or_else(|| "alembic".to_string());
    let versions_dir = ini_dir.join(&script_location).join("versions");
    for rel in files {
        if claimed.contains(rel) || rel.extension().is_none_or(|e| e != "py") {
            continue;
        }
        if rel.parent() != Some(versions_dir.as_path()) {
            continue;
        }
        let body = read_lossy(&root.join(rel));
        let version = py_assign(&body, "revision").unwrap_or_else(|| stem(rel));
        let predecessors = py_assign(&body, "down_revision").into_iter().collect();
        claimed.insert(rel.clone());
        out.push(record(
            root,
            rel,
            Framework::Alembic,
            version,
            true,
            false,
            predecessors,
        ));
    }
}

pub(super) fn discover_flyway(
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
        let Some(sql_stem) = name.strip_suffix(".sql") else {
            continue;
        };
        let mut chars = sql_stem.chars();
        let Some(kind) = chars.next() else { continue };
        if !matches!(kind, 'V' | 'U' | 'R') {
            continue;
        }
        let rest: String = chars.collect();
        let (version_part, _desc) = match rest.split_once("__") {
            Some((v, d)) => (v.to_string(), d.to_string()),
            None => {
                if kind != 'R' {
                    continue;
                }
                (String::new(), rest.clone())
            }
        };
        if kind != 'R'
            && semantic_order(&version_part).is_none()
            && timestamp_order(&version_part).is_none()
            && leading_int(&version_part).is_none()
        {
            continue;
        }
        claimed.insert(rel.clone());
        let record_version = if version_part.is_empty() {
            stem(rel)
        } else {
            version_part
        };
        let mut rec = record(
            root,
            rel,
            Framework::Flyway,
            record_version.clone(),
            kind != 'U',
            kind == 'U',
            Vec::new(),
        );
        if kind == 'R' {
            rec.version_order = i64::MAX / 2; // repeatable: after versioned
        }
        out.push(rec);
    }
}

pub(super) fn discover_liquibase(
    root: &Path,
    files: &[PathBuf],
    claimed: &mut HashSet<PathBuf>,
    out: &mut Out,
) {
    for rel in files {
        if claimed.contains(rel) || !file_name(rel).starts_with("db.changelog-master.") {
            continue;
        }
        claimed.insert(rel.clone());
        let master_dir = rel.parent().map(Path::to_path_buf).unwrap_or_default();
        if file_name(rel).ends_with(".sql") {
            out.push(record(
                root,
                rel,
                Framework::Liquibase,
                "master".to_string(),
                true,
                false,
                Vec::new(),
            ));
            continue;
        }
        // YAML/XML master: scrape include paths in order.
        let body = read_lossy(&root.join(rel));
        let mut index = 0i64;
        for include in quoted_strings(&body) {
            let inc_rel = master_dir.join(include);
            if claimed.contains(&inc_rel) || !inc_rel.exists() {
                continue;
            }
            claimed.insert(inc_rel.clone());
            index += 1;
            let mut rec = record(
                root,
                &inc_rel,
                Framework::Liquibase,
                stem(&inc_rel),
                true,
                false,
                Vec::new(),
            );
            rec.version_order = index;
            out.push(rec);
        }
    }
}

pub(super) fn discover_rails(
    root: &Path,
    files: &[PathBuf],
    claimed: &mut HashSet<PathBuf>,
    out: &mut Out,
) {
    for rel in files {
        if claimed.contains(rel) {
            continue;
        }
        let comps = components(rel);
        if comps.len() != 3 || comps[0] != "db" || comps[1] != "migrate" {
            continue;
        }
        let name = file_name(rel);
        let Some(stem) = name.strip_suffix(".rb") else {
            continue;
        };
        let Some(digits) = leading_int(stem) else {
            continue;
        };
        let digits_len = digits.to_string().len();
        if stem.len() <= digits_len || stem.as_bytes().get(digits_len).is_none_or(|b| *b != b'_') {
            continue;
        }
        claimed.insert(rel.clone());
        out.push(record(
            root,
            rel,
            Framework::Rails,
            digits.to_string(),
            true,
            false,
            Vec::new(),
        ));
    }
}

pub(super) fn discover_django(
    root: &Path,
    files: &[PathBuf],
    claimed: &mut HashSet<PathBuf>,
    out: &mut Out,
) {
    for rel in files {
        if claimed.contains(rel) {
            continue;
        }
        let comps = components(rel);
        if !comps.iter().any(|c| c == "migrations") {
            continue;
        }
        let name = file_name(rel);
        if !name.ends_with(".py") || name == "__init__.py" {
            continue;
        }
        let stem = stem(rel);
        let Some(first4) = stem.get(..4) else {
            continue;
        };
        if first4.len() != 4 || !first4.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let body = read_lossy(&root.join(rel));
        let predecessors = django_dependencies(&body);
        claimed.insert(rel.clone());
        out.push(record(
            root,
            rel,
            Framework::Django,
            stem,
            true,
            false,
            predecessors,
        ));
    }
}
