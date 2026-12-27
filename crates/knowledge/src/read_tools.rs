//! GCD-graded entity hydration and read tools (sub-phase 1.6).
//!
//! Level 1 (default) hydrates signature-level fields from
//! `code_entities`; Level 2 adds the entity body extracted by line range
//! from its source file; `get_entity` resolves name/qualified-name
//! lookups. File reads go through the `ReadCache` (1.6 todo 4) once
//! wired; until then bodies are read directly.

use std::collections::HashMap;
use std::path::Path;

use crate::readcache::{ReadCache, ReadCacheError};

/// Signature-level (GCD Level 1) entity fields from `code_entities`.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityRow {
    pub entity_id: String,
    pub name: String,
    pub qualified_name: String,
    pub entity_type: String,
    pub file_path: String,
    pub line_start: i64,
    pub line_end: i64,
    pub language: String,
    pub signature: String,
    pub is_test: bool,
    pub is_public: bool,
    pub community_id: Option<i64>,
}

const ROW_COLS: &str = "entity_id, name, qualified_name, entity_type, file_path, \
                        line_start, line_end, language, signature, is_test, \
                        is_public, community_id";

fn row_from_sql(r: &rusqlite::Row<'_>) -> rusqlite::Result<EntityRow> {
    Ok(EntityRow {
        entity_id: r.get(0)?,
        name: r.get(1)?,
        qualified_name: r.get(2)?,
        entity_type: r.get(3)?,
        file_path: r.get(4)?,
        line_start: r.get(5)?,
        line_end: r.get(6)?,
        language: r.get(7)?,
        signature: r.get(8)?,
        is_test: r.get::<_, i64>(9)? != 0,
        is_public: r.get::<_, i64>(10)? != 0,
        community_id: r.get(11)?,
    })
}

/// Batch-hydrate Level 1 rows for `ids` (missing ids are simply absent).
pub fn hydrate_l1(
    conn: &rusqlite::Connection,
    ids: &[String],
) -> Result<HashMap<String, EntityRow>, rusqlite::Error> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!("SELECT {ROW_COLS} FROM code_entities WHERE entity_id IN ({placeholders})");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), row_from_sql)?;
    for row in rows {
        let row = row?;
        out.insert(row.entity_id.clone(), row);
    }
    Ok(out)
}

/// Read `path` under `root` and return its lines (without trailing
/// newlines). Errors propagate as io errors for the caller to map.
pub fn read_source_lines(root: &Path, rel_path: &str) -> std::io::Result<Vec<String>> {
    let content = std::fs::read_to_string(root.join(rel_path))?;
    Ok(content.lines().map(|l| l.to_string()).collect())
}

/// Extract the 1-based inclusive line range `[line_start, line_end]`
/// (entity line numbers are 1-based; clamped to the file length).
pub fn extract_lines(lines: &[String], line_start: i64, line_end: i64) -> String {
    let start = (line_start.max(1) as usize).saturating_sub(1);
    let end = (line_end.max(line_start) as usize).min(lines.len());
    if start >= end {
        return String::new();
    }
    lines[start..end].join("\n")
}

/// Full entity detail (GCD Level 1 fields + community/indexed_at, plus
/// optional Level 2 body) — the `get_entity` result shape.
fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct EntityDetail {
    pub entity_id: String,
    pub name: String,
    pub qualified_name: String,
    pub entity_type: String,
    pub file_path: String,
    pub line_start: i64,
    pub line_end: i64,
    pub language: String,
    pub signature: String,
    pub is_test: bool,
    pub is_public: bool,
    pub community_id: Option<i64>,
    /// Unix seconds when the entity was indexed.
    pub indexed_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Documentation comment (sub-phase 1.8 Tier-2 field).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_comment: Option<String>,
    /// Stored body hash (internal; used for GCD freshness checks).
    #[serde(skip)]
    pub body_hash: Option<String>,
    /// True when the delivered body no longer matches `body_hash`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub body_stale: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub body_hash_mismatch: bool,
}

impl From<EntityRow> for EntityDetail {
    fn from(row: EntityRow) -> Self {
        Self {
            entity_id: row.entity_id,
            name: row.name,
            qualified_name: row.qualified_name,
            entity_type: row.entity_type,
            file_path: row.file_path,
            line_start: row.line_start,
            line_end: row.line_end,
            language: row.language,
            signature: row.signature,
            is_test: row.is_test,
            is_public: row.is_public,
            community_id: row.community_id,
            indexed_at: 0,
            body: None,
            doc_comment: None,
            body_hash: None,
            body_stale: false,
            body_hash_mismatch: false,
        }
    }
}

/// Read one entity's body text by line range (direct fs read; the
/// ReadCache path lands in the next to-do). `None` on any io failure.
pub fn entity_body(root: &Path, file_path: &str, line_start: i64, line_end: i64) -> Option<String> {
    let lines = read_source_lines(root, file_path).ok()?;
    Some(extract_lines(&lines, line_start, line_end))
}

/// Read a whole source file as text (`None` on io failure).
pub fn read_file_text(root: &Path, rel_path: &str) -> Option<String> {
    std::fs::read_to_string(root.join(rel_path)).ok()
}

/// All entities matching `name = ? OR qualified_name = ?` (optionally
/// narrowed by `file_path`), at Level 1, ordered by location.
pub fn find_entities(
    conn: &rusqlite::Connection,
    name: &str,
    file_path: Option<&str>,
) -> Result<Vec<EntityDetail>, rusqlite::Error> {
    let sql = format!(
        "SELECT {ROW_COLS}, indexed_at, doc_comment, body_hash FROM code_entities
         WHERE (name = ?1 OR qualified_name = ?1) {file_filter}
         ORDER BY file_path, line_start",
        file_filter = if file_path.is_some() {
            "AND file_path = ?2"
        } else {
            ""
        }
    );
    let mut stmt = conn.prepare(&sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<EntityDetail> {
        let row = row_from_sql(r)?;
        Ok(EntityDetail {
            indexed_at: r.get(12)?,
            doc_comment: r.get(13)?,
            body_hash: r.get(14)?,
            ..EntityDetail::from(row)
        })
    };
    let mut out = Vec::new();
    if let Some(fp) = file_path {
        let rows = stmt.query_map(rusqlite::params![name, fp], map_row)?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let rows = stmt.query_map(rusqlite::params![name], map_row)?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

/// Outcome of a `get_entity` lookup.
#[derive(Debug, Clone, PartialEq)]
pub enum GetEntityOutcome {
    One(Box<EntityDetail>),
    Many(Vec<EntityDetail>),
    NotFound,
}

/// `get_entity`: resolve by name/qualified name (optional file_path
/// disambiguation). Body is filled only for a unique hit with
/// `include_body`.
pub fn get_entity(
    conn: &rusqlite::Connection,
    root: &Path,
    name: &str,
    file_path: Option<&str>,
    include_body: bool,
    cache: Option<&ReadCache>,
) -> Result<GetEntityOutcome, rusqlite::Error> {
    let mut found = find_entities(conn, name, file_path)?;
    match found.len() {
        0 => Ok(GetEntityOutcome::NotFound),
        1 => {
            let mut detail = found.remove(0);
            if include_body {
                // Sub-phase 1.8 GCD Tier-2 fill: context-line scan,
                // body-hash validation, budget truncation (default
                // body budget — configured budgets apply via GcdLayer).
                let lines_opt = match cache {
                    Some(c) => c.lines(conn, &detail.file_path).ok(),
                    None => read_source_lines(root, &detail.file_path).ok(),
                };
                if let Some(lines) = lines_opt {
                    if !lines.is_empty() {
                        let start = crate::gcd_truncate::context_start(
                            &lines,
                            detail.line_start,
                            &detail.language,
                        );
                        let clamp =
                            |line: i64| -> usize { line.clamp(1, lines.len() as i64) as usize };
                        let own: Vec<String> =
                            lines[(clamp(detail.line_start) - 1)..clamp(detail.line_end)].to_vec();
                        let mismatch = detail.body_hash.as_deref().is_some_and(|stored| {
                            stored != crate::extract::body_hash(&own.join("\n"))
                        });
                        detail.body_stale = mismatch;
                        detail.body_hash_mismatch = mismatch;
                        let slice: Vec<String> =
                            lines[(clamp(start) - 1)..clamp(detail.line_end)].to_vec();
                        detail.body = Some(crate::gcd_truncate::truncate_body(
                            &slice,
                            start,
                            500,
                            &detail.language,
                        ));
                    }
                } else {
                    detail.body =
                        entity_body(root, &detail.file_path, detail.line_start, detail.line_end);
                }
            }
            Ok(GetEntityOutcome::One(Box::new(detail)))
        }
        _ => Ok(GetEntityOutcome::Many(found)),
    }
}

/// One entity as listed in a `get_file` summary.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FileEntityRef {
    pub name: String,
    pub line_start: i64,
    pub entity_type: String,
}

/// The `get_file` response shape.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct GetFileResponse {
    pub path: String,
    pub language: String,
    pub total_lines: usize,
    pub content_returned: String,
    pub content: String,
    pub entities_in_file: Vec<FileEntityRef>,
    pub hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_note: Option<String>,
}

/// Map a path's extension to a language label (matches indexed
/// `language` values; `unknown` otherwise).
pub fn language_for_path(path: &str) -> String {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "py" => "python",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" => "javascript",
        "go" => "go",
        "java" => "java",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" => "cpp",
        "rb" => "ruby",
        "toml" => "toml",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "sql" => "sql",
        _ => "unknown",
    }
    .to_string()
}

/// `get_file`: summary (first 50 lines + entity signatures), explicit
/// line range, or full content — always through the ReadCache, with
/// project-root containment enforced there.
pub fn get_file(
    conn: &rusqlite::Connection,
    cache: &ReadCache,
    path: &str,
    full: bool,
    lines: Option<(u32, u32)>,
    gcd_file_max_tokens: u32,
) -> Result<GetFileResponse, ReadCacheError> {
    let text = cache.read_text(conn, path)?;
    let content = text.content.as_str();
    let all_lines: Vec<&str> = content.lines().collect();
    let total_lines = all_lines.len();
    let rel_string = path.replace('\\', "/");
    let rel_string = rel_string.trim_start_matches("./").to_string();

    let mut entities_in_file = Vec::new();
    let mut signatures: Vec<String> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT name, line_start, entity_type, signature FROM code_entities
             WHERE file_path = ?1 ORDER BY line_start",
        )?;
        let rows = stmt.query_map(rusqlite::params![rel_string], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (name, line_start, entity_type, signature) = row?;
            if !signature.is_empty() {
                signatures.push(signature);
            }
            entities_in_file.push(FileEntityRef {
                name,
                line_start,
                entity_type,
            });
        }
    }

    let (content_returned, out_content, size_note) = if let Some((start, end)) = lines {
        let s = (start.max(1) as usize).min(total_lines.max(1));
        let e = (end as usize).clamp(s, total_lines.max(s));
        let slice = if s >= 1 && s <= total_lines && e <= total_lines && s <= e {
            all_lines[s - 1..e].join("\n")
        } else {
            String::new()
        };
        (format!("lines:{s}-{e}"), slice, None)
    } else if full {
        let approx_tokens = (content.chars().count() / 4) as u64;
        let note = if approx_tokens > u64::from(gcd_file_max_tokens) {
            Some("Large file - consider using line ranges".to_string())
        } else {
            None
        };
        ("full".to_string(), content.to_string(), note)
    } else {
        let mut summary = all_lines
            .iter()
            .take(50)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        if !signatures.is_empty() {
            summary.push_str("\n\n// Entity signatures in this file:\n");
            summary.push_str(&signatures.join("\n"));
        }
        ("summary".to_string(), summary, None)
    };

    Ok(GetFileResponse {
        path: rel_string,
        language: language_for_path(path),
        total_lines,
        content_returned,
        content: out_content,
        entities_in_file,
        hash: text.hash,
        size_note,
    })
}

/// The `get_callers` response shape.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct GetCallersResponse {
    pub target: String,
    pub depth: u32,
    pub total_callers: usize,
    pub callers: Vec<crate::queries::CallerDetail>,
}

/// Outcome of a `get_callers` lookup.
#[derive(Debug, Clone, PartialEq)]
pub enum GetCallersOutcome {
    Found(GetCallersResponse),
    NotFound,
    /// Qualified names of the ambiguous matches (disambiguate by
    /// passing `file_path` or a qualified name).
    Ambiguous(Vec<String>),
}

/// `get_callers`: resolve the target like `get_entity`, then BFS the
/// `Calls` graph to `depth` (clamped 1..=3, max 100 callers).
pub fn get_callers_tool(
    conn: &rusqlite::Connection,
    entity_name: &str,
    file_path: Option<&str>,
    depth: u32,
) -> Result<GetCallersOutcome, rusqlite::Error> {
    let found = find_entities(conn, entity_name, file_path)?;
    match found.len() {
        0 => Ok(GetCallersOutcome::NotFound),
        1 => {
            let target = &found[0];
            let clamped = depth.clamp(1, 3);
            let mut callers = crate::queries::get_callers_depth(conn, &target.entity_id, clamped)?;
            // Sub-phase 1.8: callers are Tier-1 (default signature
            // budget; configured budgets apply via GcdLayer paths).
            for caller in &mut callers {
                caller.signature = crate::gcd_truncate::truncate_signature(&caller.signature, 50);
            }
            Ok(GetCallersOutcome::Found(GetCallersResponse {
                target: target.qualified_name.clone(),
                depth: clamped,
                total_callers: callers.len(),
                callers,
            }))
        }
        _ => Ok(GetCallersOutcome::Ambiguous(
            found.iter().map(|e| e.qualified_name.clone()).collect(),
        )),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::hybrid::{GcdScope, HybridOptions, HybridSearcher};
    use crate::search::SearchService;
    use std::fs;

    const LIB_RS: &str =
        "pub fn validate(token: &str) -> bool {\n    let ok = !token.is_empty();\n    ok\n}\n";

    fn setup(tag: &str) -> (std::path::PathBuf, rusqlite::Connection) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "agent-readtools-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/lib.rs"), LIB_RS).unwrap();
        let db_path = root.join("index.db");
        let conn = agent_core::db::open(&db_path).unwrap();
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
                 file_path, line_start, line_end, language, signature, body_hash,
                 doc_comment, indexed_at, git_commit)
             VALUES ('v1', 'validate', 'crate::validate', 'Function', 'src/lib.rs',
                     1, 4, 'rust', 'pub fn validate(token: &str) -> bool',
                     'h', 'alpha validate token', 0, 'test')",
            [],
        )
        .unwrap();
        (root, conn)
    }

    /// Guide test 6 — GCD levels in search and get_entity.
    #[test]
    fn gcd_levels_and_get_entity() {
        let (root, conn) = setup("gcd6");
        // get_entity both modes.
        let no_body = get_entity(&conn, &root, "validate", None, false, None).unwrap();
        match &no_body {
            GetEntityOutcome::One(d) => {
                assert!(d.body.is_none());
                assert!(d.signature.contains("validate"));
            }
            other => panic!("expected One, got {other:?}"),
        }
        let with_body = get_entity(&conn, &root, "validate", None, true, None).unwrap();
        match &with_body {
            GetEntityOutcome::One(d) => {
                let body = d.body.as_ref().expect("body present");
                assert!(body.contains("let ok"), "body: {body}");
                assert!(body.starts_with("pub fn validate"));
            }
            other => panic!("expected One, got {other:?}"),
        }
        assert_eq!(
            get_entity(&conn, &root, "missing_fn", None, false, None).unwrap(),
            GetEntityOutcome::NotFound
        );

        // Search scopes via a BM25-only hybrid searcher rooted at the
        // temp project (body/file reads resolve under root).
        let index_dir = root.join("search-index");
        let (svc, _rebuilt) = SearchService::open_or_create(&index_dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();
        let searcher = HybridSearcher::new(Some(svc), None, 60, true).with_root(root.clone());

        let l1 = searcher
            .search(
                &conn,
                "alpha validate token",
                &HybridOptions {
                    scope: GcdScope::Signatures,
                    ..HybridOptions::default()
                },
            )
            .unwrap();
        assert_eq!(l1.results.len(), 1);
        assert!(l1.results[0].body.is_none());
        assert!(l1.results[0].file_content.is_none());
        assert!(l1.results[0].signature.contains("validate"));

        let l2 = searcher
            .search(
                &conn,
                "alpha validate token",
                &HybridOptions {
                    scope: GcdScope::Bodies,
                    ..HybridOptions::default()
                },
            )
            .unwrap();
        let body = l2.results[0].body.as_ref().expect("L2 body");
        assert!(body.contains("let ok"), "L2 body: {body}");

        let l3 = searcher
            .search(
                &conn,
                "alpha validate token",
                &HybridOptions {
                    scope: GcdScope::Files,
                    ..HybridOptions::default()
                },
            )
            .unwrap();
        assert_eq!(
            l3.results[0].file_content.as_deref(),
            Some(LIB_RS),
            "L3 file content must be the whole file"
        );
        drop(conn);
        fs::remove_dir_all(&root).ok();
    }

    /// Guide test 8 (tool level) — get_callers resolves by qualified
    /// name and returns the guide response shape.
    #[test]
    fn get_callers_tool_depth1() {
        let (root, conn) = setup("callers8");
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
                 file_path, line_start, line_end, language, signature, body_hash,
                 doc_comment, indexed_at, git_commit)
             VALUES ('auth1', 'authenticate', 'api::auth::authenticate', 'Function',
                     'src/api.rs', 28, 40, 'rust', 'pub fn authenticate()', 'h', NULL, 0, 'test')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO entity_edges (edge_id, from_entity_id, to_entity_id,
                 from_qualified_name, to_qualified_name, edge_type, weight, git_commit)
             VALUES ('e1', 'auth1', 'v1', 'api::auth::authenticate', 'crate::validate', 'Calls', 1.0, 'test')",
            [],
        )
        .unwrap();
        let outcome = get_callers_tool(&conn, "crate::validate", None, 1).unwrap();
        match outcome {
            GetCallersOutcome::Found(resp) => {
                assert_eq!(resp.target, "crate::validate");
                assert_eq!(resp.depth, 1);
                assert_eq!(resp.total_callers, 1);
                assert_eq!(resp.callers[0].entity_id, "auth1");
                assert_eq!(resp.callers[0].name, "authenticate");
            }
            other => panic!("expected Found, got {other:?}"),
        }
        assert_eq!(
            get_callers_tool(&conn, "nope", None, 1).unwrap(),
            GetCallersOutcome::NotFound
        );
        drop(conn);
        fs::remove_dir_all(&root).ok();
    }
}
