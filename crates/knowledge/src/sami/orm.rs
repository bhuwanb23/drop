//! ORM model detection + linking (sub-phase 1.10): finds model
//! classes in `code_entities` (Django, SQLAlchemy, TypeORM, JPA,
//! ActiveRecord) plus Diesel `table!` macros, and writes
//! `edge_type = 'Migrates'` rows into `entity_edges` with
//! `to_entity_id = NULL` and `to_qualified_name` = table name
//! (full cross-graph joins are Phase 11). Detection mixes
//! signature markers with bounded source scans (Meta `db_table`,
//! `__tablename__`, decorators above the class) — source scans
//! stop at the next top-level class or after 80 lines.

use std::collections::{HashMap, HashSet};
use std::path::Path;

struct EntityRow {
    entity_id: String,
    name: String,
    qualified_name: String,
    file_path: String,
    line_start: i64,
    signature: String,
    language: String,
}

fn read_lines(root: &Path, rel: &str, cache: &mut HashMap<String, Vec<String>>) -> Vec<String> {
    cache
        .entry(rel.to_string())
        .or_insert_with(|| {
            std::fs::read(root.join(rel)).map_or_else(
                |_| Vec::new(),
                |b| {
                    String::from_utf8_lossy(&b)
                        .lines()
                        .map(str::to_string)
                        .collect()
                },
            )
        })
        .clone()
}

/// First quoted literal in `s` starting the search at byte `from`.
fn quoted_after(s: &str, from: usize) -> Option<String> {
    let bytes = s.as_bytes();
    let mut i = from.min(bytes.len());
    while i < bytes.len() {
        let q = bytes[i];
        if q == b'\'' || q == b'"' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != q {
                j += 1;
            }
            return Some(s[i + 1..j].to_string());
        }
        i += 1;
    }
    None
}

/// Lines of the class body window: from `start` (0-based) up to
/// the next top-level `class ` or 80 lines, whichever is first.
fn class_window(lines: &[String], start: usize) -> &[String] {
    let mut end = (start + 80).min(lines.len());
    for (off, line) in lines.iter().enumerate().skip(start + 1) {
        if line.starts_with("class ") {
            end = off;
            break;
        }
    }
    &lines[start..end]
}

fn pluralize(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with('y')
        && lower.len() > 1
        && !matches!(
            lower.as_bytes()[lower.len() - 2],
            b'a' | b'e' | b'i' | b'o' | b'u'
        )
    {
        format!("{}ies", &lower[..lower.len() - 1])
    } else if lower.ends_with(['s', 'x']) || lower.ends_with("ch") || lower.ends_with("sh") {
        format!("{lower}es")
    } else {
        format!("{lower}s")
    }
}

fn django_app_label(file_path: &str) -> String {
    let comps: Vec<&str> = file_path.split('/').collect();
    let stem = comps
        .last()
        .and_then(|f| f.strip_suffix(".py"))
        .unwrap_or("");
    // <app>/models.py → <app>; <app>/models/x.py → <app>; else parent dir.
    if stem == "models" && comps.len() >= 2 {
        return comps[comps.len() - 2].to_string();
    }
    if comps.len() >= 3 && comps[comps.len() - 2] == "models" {
        return comps[comps.len() - 3].to_string();
    }
    if comps.len() >= 2 {
        return comps[comps.len() - 2].to_string();
    }
    "app".to_string()
}

/// Decorator argument in the few lines above a declaration
/// (`@Entity('x')`, `@Table(name = "x")`).
fn decorator_table(
    lines: &[String],
    line_start_1based: i64,
    marker: &str,
) -> Option<Option<String>> {
    let idx = (line_start_1based.max(1) - 1) as usize;
    let from = idx.saturating_sub(6);
    for line in &lines[from..idx.min(lines.len())] {
        if let Some(pos) = line.find(marker) {
            let after = &line[pos + marker.len()..];
            if marker == "@Table" {
                return Some(quoted_after(after, after.find('=').map_or(0, |e| e + 1)));
            }
            return Some(quoted_after(after, 0));
        }
    }
    None
}

fn detect_table(
    root: &Path,
    entity: &EntityRow,
    cache: &mut HashMap<String, Vec<String>>,
) -> Option<String> {
    let lines = read_lines(root, &entity.file_path, cache);
    let start = (entity.line_start.max(1) - 1) as usize;
    match entity.language.as_str() {
        "python" => {
            let window = class_window(&lines, start.min(lines.len()));
            let mut db_table: Option<String> = None;
            let mut tablename: Option<String> = None;
            for line in window {
                if db_table.is_none() {
                    if let Some(pos) = line.find("db_table") {
                        db_table = quoted_after(line, pos);
                    }
                }
                if tablename.is_none() {
                    if let Some(pos) = line.find("__tablename__") {
                        tablename = quoted_after(line, pos);
                    }
                }
            }
            if let Some(t) = db_table {
                return Some(t);
            }
            if let Some(t) = tablename {
                return Some(t);
            }
            let sig = entity.signature.as_str();
            if sig.contains("models.Model") || sig.contains("(Model)") {
                return Some(format!(
                    "{}_{}",
                    django_app_label(&entity.file_path),
                    entity.name.to_lowercase()
                ));
            }
            if sig.contains("(Base)") {
                return Some(entity.name.to_lowercase());
            }
            None
        }
        "typescript" | "javascript" => {
            match decorator_table(&lines, entity.line_start, "@Entity")? {
                Some(t) if !t.is_empty() => Some(t),
                _ => Some(entity.name.to_lowercase()),
            }
        }
        "java" => {
            let above = &lines[..(entity.line_start.max(1) - 1) as usize]
                .iter()
                .rev()
                .take(6)
                .cloned()
                .collect::<Vec<_>>();
            let has_entity = above.iter().any(|l| l.contains("@Entity"));
            if !has_entity {
                return None;
            }
            match decorator_table(&lines, entity.line_start, "@Table") {
                Some(Some(t)) if !t.is_empty() => Some(t),
                _ => Some(entity.name.to_lowercase()),
            }
        }
        "ruby" => {
            let sig = entity.signature.as_str();
            if sig.contains("ActiveRecord::Base") || sig.contains("ApplicationRecord") {
                Some(pluralize(&entity.name))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Diesel `table! { users (id) { … } }` scan: link the table name
/// to the file's module entity when one exists.
fn diesel_links(
    root: &Path,
    conn: &rusqlite::Connection,
    cache: &mut HashMap<String, Vec<String>>,
    links: &mut HashSet<(String, String, String)>, // (entity_id, qualified, table)
) -> Result<(), rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT entity_id, qualified_name, file_path FROM code_entities
         WHERE entity_type = 'Module' AND language = 'rust'",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut modules: Vec<(String, String, String)> = Vec::new();
    for row in rows {
        modules.push(row?);
    }
    drop(stmt);
    for (entity_id, qualified, file_path) in modules {
        let lines = read_lines(root, &file_path, cache);
        for line in &lines {
            if let Some(pos) = line.find("table!") {
                let after = &line[pos + "table!".len()..];
                let name: String = after
                    .trim_start()
                    .trim_start_matches('{')
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    links.insert((entity_id.clone(), qualified.clone(), name));
                }
            }
        }
    }
    Ok(())
}

/// Relink all ORM models (full rebuild of Migrates edges).
/// Returns the number of model→table links written.
pub fn link_orm_models(
    root: &Path,
    conn: &rusqlite::Connection,
    git_commit: &str,
) -> Result<usize, rusqlite::Error> {
    conn.execute("DELETE FROM entity_edges WHERE edge_type = 'Migrates'", [])?;
    let mut entities: Vec<EntityRow> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT entity_id, name, qualified_name, file_path, line_start, signature, language
             FROM code_entities WHERE entity_type = 'Class'",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(EntityRow {
                entity_id: r.get(0)?,
                name: r.get(1)?,
                qualified_name: r.get(2)?,
                file_path: r.get(3)?,
                line_start: r.get(4)?,
                signature: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                language: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
            })
        })?;
        for row in rows {
            entities.push(row?);
        }
    }
    let mut cache: HashMap<String, Vec<String>> = HashMap::new();
    let mut links: HashSet<(String, String, String)> = HashSet::new();
    for entity in &entities {
        if let Some(table) = detect_table(root, entity, &mut cache) {
            links.insert((
                entity.entity_id.clone(),
                entity.qualified_name.clone(),
                table,
            ));
        }
    }
    diesel_links(root, conn, &mut cache, &mut links)?;
    let tx = conn.unchecked_transaction()?;
    let mut count = 0usize;
    {
        let mut stmt = tx.prepare(
            "INSERT OR IGNORE INTO entity_edges (edge_id, from_entity_id, to_entity_id,
                 from_qualified_name, to_qualified_name, edge_type, weight, confidence, git_commit)
             VALUES (?1, ?2, NULL, ?3, ?4, 'Migrates', 1.0, 1.0, ?5)",
        )?;
        for (entity_id, qualified, table) in &links {
            stmt.execute(rusqlite::params![
                format!("migrates-{entity_id}-{table}"),
                entity_id,
                qualified,
                table,
                git_commit,
            ])?;
            count += 1;
        }
    }
    tx.commit()?;
    Ok(count)
}
