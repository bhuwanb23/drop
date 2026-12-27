use agent_core::config;
use agent_core::db;
use agent_core::types::AgentError;
use clap::{Args, Subcommand};

use crate::cli::GlobalArgs;
use crate::output::{Color, Output};

const LONG_ABOUT: &str = "Manage the knowledge graph index.\n\n\
Examples:\n  \
agent index rebuild\n  \
agent index status\n  \
agent index clear --force";

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct IndexArgs {
    #[command(subcommand)]
    pub command: IndexCommand,
}

#[derive(Debug, Subcommand)]
pub enum IndexCommand {
    /// Walk the project and rebuild all index data (Phase 1).
    Rebuild(RebuildArgs),
    /// Show current index state and entity count.
    Status,
    /// Delete all index data, keeping sessions and memory.
    Clear(ClearArgs),
}

const REBUILD_ABOUT: &str = "Rebuild the knowledge graph index.\n\n\
Examples:\n  \
agent index rebuild\n  \
agent index rebuild --languages rust,python --no-embeddings";

#[derive(Debug, Args)]
#[command(long_about = REBUILD_ABOUT)]
pub struct RebuildArgs {
    /// Only index these languages (comma separated).
    #[arg(long, value_name = "LANG,...", value_delimiter = ',')]
    pub languages: Vec<String>,

    /// Number of parallel parsing workers. Default: logical CPUs.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub workers: Option<u32>,

    /// Skip embedding generation.
    #[arg(long)]
    pub no_embeddings: bool,
}

const CLEAR_ABOUT: &str = "Delete all knowledge graph index data.\n\n\
Examples:\n  \
agent index clear\n  \
agent index clear --force";

#[derive(Debug, Args)]
#[command(long_about = CLEAR_ABOUT)]
pub struct ClearArgs {
    /// Skip the confirmation prompt.
    #[arg(long)]
    pub force: bool,
}

pub fn execute(args: IndexArgs, global: GlobalArgs) -> Result<(), AgentError> {
    let output = Output::from_global(&global);
    let root = &global.resolved_project_root;
    match args.command {
        IndexCommand::Rebuild(rebuild) => rebuild_index(rebuild, root, &output),
        IndexCommand::Status => index_status(root, &output),
        IndexCommand::Clear(clear) => {
            output.debug(&format!("index clear force={}", clear.force));
            output.line(&format!(
                "Index clear not yet implemented (Phase 1). Would clear index data in {}.",
                root.join(db::DEFAULT_DB_REL_PATH).display()
            ));
            Ok(())
        }
    }
}

fn rebuild_index(
    args: RebuildArgs,
    root: &std::path::Path,
    output: &Output,
) -> Result<(), AgentError> {
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }
    output.debug(&format!(
        "languages={:?} workers={:?} no_embeddings={}",
        args.languages, args.workers, args.no_embeddings
    ));
    let options = knowledge::RebuildOptions {
        languages: args.languages.clone(),
        workers: args.workers,
        no_embeddings: args.no_embeddings,
    };
    let stats = knowledge::rebuild_index(root, &options)?;
    output.line(&format!(
        "Indexed {} entities from {} files in {} ms",
        stats.entities_indexed, stats.files_indexed, stats.duration_ms
    ));
    match stats.bm25_documents {
        Some(n) => output.line(&format!("BM25 index: {n} documents")),
        None => output.line("BM25 index: unavailable (see logs)"),
    }
    Ok(())
}

fn index_status(root: &std::path::Path, output: &Output) -> Result<(), AgentError> {
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }

    let db_path = root.join(db::DEFAULT_DB_REL_PATH);
    let (conn, _path) = db::open_project(root).map_err(|e| AgentError::Database {
        message: e.to_string(),
        query: None,
    })?;
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM code_entities", [], |row| row.get(0))
        .map_err(|e| AgentError::Database {
            message: e.to_string(),
            query: Some("SELECT COUNT(*) FROM code_entities".into()),
        })?;

    output.line(&format!("Index Status: {}", db_path.display()));
    if total == 0 {
        output.line("Index is empty. Run 'agent index rebuild' to build it.");
        return Ok(());
    }

    output.line(&format!(
        "Entities: {}",
        output.paint(&total.to_string(), Color::Green)
    ));
    let mut stmt = conn
        .prepare("SELECT entity_type, COUNT(*) FROM code_entities GROUP BY entity_type ORDER BY COUNT(*) DESC")
        .map_err(|e| AgentError::Database {
            message: e.to_string(),
            query: None,
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|e| AgentError::Database {
            message: e.to_string(),
            query: None,
        })?;
    for row in rows {
        let (entity_type, count) = row.map_err(|e| AgentError::Database {
            message: e.to_string(),
            query: None,
        })?;
        output.line(&format!("  {entity_type:<12} {count:>6}"));
    }

    // Language breakdown.
    let mut lang_stmt = conn
        .prepare(
            "SELECT language, COUNT(*) FROM code_entities GROUP BY language ORDER BY COUNT(*) DESC",
        )
        .map_err(|e| db_err(e, None))?;
    let lang_rows = lang_stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|e| db_err(e, None))?;
    output.line("Languages:");
    for row in lang_rows {
        let (language, count) = row.map_err(|e| db_err(e, None))?;
        output.line(&format!("  {language:<12} {count:>6}"));
    }

    // Edge Graph block (sub-phase 1.3): resolved edges by type, external
    // share, permanent stub store size, and connectivity coverage.
    let total_edges = count_rows(&conn, "SELECT COUNT(*) FROM entity_edges")?;
    let resolved_targets = count_rows(
        &conn,
        "SELECT COUNT(*) FROM entity_edges WHERE to_entity_id IS NOT NULL",
    )?;
    let stub_count = count_rows(&conn, "SELECT COUNT(*) FROM unresolved_edges")?;
    output.line("Edge Graph:");
    output.line(&format!(
        "  edges: {total_edges} total, {resolved_targets} resolved to entities, {} external",
        total_edges - resolved_targets
    ));
    output.line(&format!(
        "  stubs (permanent store): {stub_count} unresolved edge stubs"
    ));
    let mut edge_stmt = conn
        .prepare(
            "SELECT edge_type, COUNT(*) FROM entity_edges GROUP BY edge_type ORDER BY COUNT(*) DESC",
        )
        .map_err(|e| db_err(e, None))?;
    let edge_rows = edge_stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|e| db_err(e, None))?;
    output.line("  by type:");
    for row in edge_rows {
        let (edge_type, count) = row.map_err(|e| db_err(e, None))?;
        let pct = if total_edges > 0 {
            count as f64 * 100.0 / total_edges as f64
        } else {
            0.0
        };
        output.line(&format!("    {edge_type:<12} {count:>6} ({pct:.1}%)"));
    }
    match knowledge::resolve::compute_coverage(&conn) {
        Ok(cov) => output.line(&format!(
            "  connectivity: outgoing {:.1}%, incoming {:.1}%, largest component {} of {} entities",
            cov.outgoing_fraction * 100.0,
            cov.incoming_fraction * 100.0,
            cov.largest_component,
            cov.total_entities
        )),
        Err(e) => output.line(&format!("  connectivity: unavailable ({e})")),
    }

    // Currency: last indexed commit vs current HEAD, plus changed files.
    let last_commit: Option<String> = conn
        .query_row(
            "SELECT git_commit FROM file_index_cache ORDER BY indexed_at DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .ok();
    let head = knowledge::detector::head_commit(root);
    match &last_commit {
        Some(commit) if *commit == head => {
            output.line(&format!(
                "Index is current (commit {})",
                &head[..head.len().min(12)]
            ));
        }
        Some(commit) => {
            output.line(&format!(
                "Index is stale: indexed at {}, HEAD is {}",
                &commit[..commit.len().min(12)],
                &head[..head.len().min(12)]
            ));
        }
        None => output.line("Index metadata missing."),
    }
    let changed = count_changed_files(root, &conn)?;
    output.line(&format!("Files changed since last index: {changed}"));
    // BM25 search index state (sub-phase 1.4).
    let bm25_dir = root.join(knowledge::SEARCH_INDEX_REL_PATH);
    let snap = knowledge::search::status_snapshot(&bm25_dir, &conn);
    output.line("BM25 Search Index (Tantivy):");
    if !snap.present {
        output.line("  Status:          ✗ not built — run 'agent index rebuild'");
    } else {
        let hash_matches =
            snap.schema_hash_stored.as_deref() == Some(snap.schema_hash_current.as_str());
        let stale = !hash_matches || snap.documents as i64 != snap.entity_count;
        if stale {
            output.line("  Status:          ⚠ stale (run 'agent index rebuild' to sync)");
        } else {
            output.line("  Status:          ✓ current");
        }
        output.line(&format!(
            "  Documents:       {} indexed ({} entities)",
            snap.documents, snap.entity_count
        ));
        if snap.segments == 1 {
            output.line("  Segments:        1 (merged)");
        } else {
            output.line(&format!("  Segments:        {}", snap.segments));
        }
        output.line(&format!(
            "  Index size:      {:.1} MB",
            snap.size_bytes as f64 / 1_000_000.0
        ));
        output.line(&format!(
            "  Schema version:  {} ({})",
            snap.schema_hash_current,
            if hash_matches {
                "matches"
            } else {
                "mismatch — rebuild required"
            }
        ));
        match snap.last_updated {
            Some(t) => output.line(&format!("  Last updated:    {}", ago(t))),
            None => output.line("  Last updated:    unknown"),
        }
    }
    output.line("Semantic index: not built (Phase 1.5)");
    Ok(())
}

fn ago(t: std::time::SystemTime) -> String {
    let secs = t.elapsed().map_or(0, |d| d.as_secs());
    match secs {
        0..60 => "just now".to_string(),
        60..3600 => format!("{} minutes ago", secs / 60),
        3600..86400 => format!("{} hours ago", secs / 3600),
        _ => format!("{} days ago", secs / 86400),
    }
}

fn db_err(e: rusqlite::Error, query: Option<&str>) -> AgentError {
    AgentError::Database {
        message: e.to_string(),
        query: query.map(str::to_string),
    }
}

fn count_rows(conn: &rusqlite::Connection, sql: &str) -> Result<i64, AgentError> {
    conn.query_row(sql, [], |row| row.get(0))
        .map_err(|e| db_err(e, Some(sql)))
}

/// Count source files whose (hash, commit) differ from `file_index_cache`
/// (hash-only walk: no parsing).
fn count_changed_files(
    root: &std::path::Path,
    conn: &rusqlite::Connection,
) -> Result<u32, AgentError> {
    let mut stmt = conn
        .prepare("SELECT file_path, file_hash, git_commit FROM file_index_cache")
        .map_err(|e| db_err(e, None))?;
    let mut cache: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| db_err(e, None))?;
    for row in rows {
        let (path, hash, commit) = row.map_err(|e| db_err(e, None))?;
        cache.insert(path, (hash, commit));
    }
    drop(stmt);

    let head = knowledge::detector::head_commit(root);
    let (items, _) = knowledge::walker::walk(root);
    let mut changed = 0u32;
    for item in &items {
        let rel = item.rel_path.to_string_lossy().replace('\\', "/");
        let fresh = std::fs::read(root.join(&item.rel_path))
            .map(|b| knowledge::detector::file_hash(&b))
            .unwrap_or_default();
        match cache.get(&rel) {
            Some((hash, commit)) if *hash == fresh && *commit == head => {}
            _ => changed += 1,
        }
    }
    Ok(changed)
}
