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

    /// Skip the SAMI schema-graph stage.
    #[arg(long)]
    pub no_schema: bool,

    /// Show per-stage warnings and detailed progress.
    #[arg(long)]
    pub verbose: bool,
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
        IndexCommand::Clear(clear) => clear_index(clear, root, &output),
    }
}

fn clear_index(args: ClearArgs, root: &std::path::Path, output: &Output) -> Result<(), AgentError> {
    output.debug(&format!("index clear force={}", args.force));
    if !args.force {
        output.line(
            "Clear all index data? Entities, edges, embeddings, communities and the \
             BM25 index will be removed (schema graph data is preserved). [y/N]",
        );
        let mut answer = String::new();
        std::io::stdin()
            .read_line(&mut answer)
            .map_err(|e| AgentError::Internal {
                message: format!("read confirmation: {e}"),
                context: Some("agent index clear".into()),
            })?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            output.line("Aborted — index unchanged.");
            return Ok(());
        }
    }
    let (mut conn, _path) = db::open_project(root).map_err(|e| AgentError::Database {
        message: e.to_string(),
        query: None,
    })?;
    let search_dir = root.join(knowledge::SEARCH_INDEX_REL_PATH);
    let report = knowledge::clear_index_data(&mut conn, &search_dir)?;
    output.line(&format!(
        "Cleared {} entities, {} edges, {} embeddings, {} communities, {} DFPEP cache rows{}",
        report.entities_removed,
        report.edges_removed,
        report.embeddings_removed,
        report.communities_removed,
        report.dfpep_rows_removed,
        if report.search_dir_removed {
            " and the BM25 search index"
        } else {
            ""
        },
    ));
    Ok(())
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
        "languages={:?} workers={:?} no_embeddings={} no_schema={} verbose={}",
        args.languages, args.workers, args.no_embeddings, args.no_schema, args.verbose
    ));
    let options = knowledge::RebuildOptions {
        languages: args.languages.clone(),
        workers: args.workers,
        no_embeddings: args.no_embeddings,
        no_schema: args.no_schema,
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
    match &stats.embedding_model {
        Some(model) => output.line(&format!(
            "Semantic index: {} entities ({model}, {} ms)",
            stats.embeddings_written, stats.embedding_duration_ms
        )),
        None => output.line("Semantic index: unavailable"),
    }
    match stats.communities_detected {
        Some(n) => output.line(&format!(
            "Communities: {} functional + {} isolated (Q={:.2})",
            n,
            stats.isolated_entities.unwrap_or(0),
            stats.community_modularity.unwrap_or(0.0)
        )),
        None => output.line("Communities: unavailable"),
    }
    match &stats.verification_status {
        Some(s) => output.line(&format!("Verification: {s}")),
        None => output.line("Verification: unavailable"),
    }
    if args.verbose {
        for w in &stats.stage_warnings {
            output.line(&format!("  ⚠ {w}"));
        }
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
    // Index State header from the Stage-11 metadata record (1.12).
    match knowledge::verification::read_metadata(&conn) {
        Some(meta) => output.line(&format!(
            "Index State:      {} ({}, {} ms) — verification {} ({} passed, {} warnings, {} failed)",
            &meta.git_commit[..meta.git_commit.len().min(12)],
            meta.mode,
            meta.total_duration_ms,
            meta.verification_status,
            meta.verification_passed,
            meta.verification_warnings,
            meta.verification_failed
        )),
        None => output.line("Index State:      no rebuild metadata (pre-1.12 index)"),
    }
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
    // Semantic embedding index state (sub-phase 1.5).
    match knowledge::embed::status_snapshot(&conn) {
        Ok(status) => {
            output.line("Semantic Embedding Index:");
            let pct = status.coverage_pct();
            if status.total == 0 {
                output.line("  Status:          ✗ not built (no entities indexed)");
            } else if status.embedded == 0 {
                // Nothing stored: distinguish "not built yet" (a provider
                // is reachable or cached) from "unavailable".
                let tags = config::probe_ollama_models(&loaded.config.ollama.host);
                let kind = knowledge::embed::select_provider(
                    tags.as_deref(),
                    &loaded.config.ollama.embedding_model,
                    loaded.config.ollama.pull_on_start,
                );
                let models_cached = root
                    .join(knowledge::MODELS_REL_PATH)
                    .read_dir()
                    .map(|mut entries| entries.next().is_some())
                    .unwrap_or(false);
                if kind == knowledge::embed::ProviderKind::Ollama || models_cached {
                    output.line("  Status:          ✗ not built — run 'agent index rebuild'");
                } else {
                    output.line("  Status:          ⚠ unavailable (no embedding provider)");
                }
                output.line(&format!("  Entities:        0/{} embedded", status.total));
            } else {
                let current = status.missing == 0 && status.stale == 0;
                if current {
                    output.line("  Status:          ✓ current");
                } else {
                    output.line(&format!("  Status:          ⚠ partial ({pct:.0}%)"));
                }
                let model_label = status.model_name.as_deref().unwrap_or("mixed models");
                let mode_note = if status.model_name.as_deref()
                    == Some(knowledge::embed::OLLAMA_STORED_MODEL)
                {
                    " (asymmetric)"
                } else {
                    ""
                };
                output.line(&format!(
                    "  Model:           {model_label} ({}-dim{mode_note})",
                    status.dimensions
                ));
                let backend = match status.model_name.as_deref() {
                    Some(knowledge::embed::OLLAMA_STORED_MODEL) => "Ollama",
                    Some(knowledge::embed::FASTEMBED_STORED_MODEL) => "fastembed (local ONNX)",
                    _ => "mixed/unknown",
                };
                output.line(&format!("  Backend:         {backend}"));
                output.line(&format!(
                    "  Entities:        {}/{} embedded ({pct:.0}%)",
                    status.embedded, status.total
                ));
                output.line(&format!("  Missing:         {}", status.missing));
                output.line(&format!("  Stale:           {}", status.stale));
                output.line(&format!(
                    "  Total BLOB size: {:.2} MB",
                    status.blob_bytes as f64 / 1_000_000.0
                ));
                match status.last_updated {
                    Some(ts) if ts > 0 => output.line(&format!(
                        "  Last updated:    {}",
                        ago(std::time::SystemTime::UNIX_EPOCH
                            + std::time::Duration::from_secs(ts as u64))
                    )),
                    _ => output.line("  Last updated:    unknown"),
                }
            }
        }
        Err(e) => output.line(&format!(
            "Semantic Embedding Index: status unavailable ({e})"
        )),
    }
    // Louvain community structure (sub-phase 1.7).
    output.line("Community Structure (Louvain):");
    match knowledge::louvain::status_snapshot(&conn) {
        Ok(status) if status.detected => {
            output.line(&format!(
                "  Status:          ✓ detected — {} functional communities, {} isolated entities",
                status.functional, status.isolated
            ));
            output.line(&format!(
                "  Modularity Q:    {:.2} ({})",
                status.modularity,
                knowledge::louvain::modularity_band(status.modularity)
            ));
            output.line(&format!(
                "  Resolution γ:    {}",
                loaded.config.knowledge.community_resolution
            ));
            if !status.top.is_empty() {
                output.line("  Top communities:");
                for c in &status.top {
                    let lang_note = c
                        .dominant_language
                        .as_deref()
                        .map(|l| {
                            let mut chars = l.chars();
                            let capitalized = match chars.next() {
                                Some(first) => {
                                    first.to_uppercase().collect::<String>() + chars.as_str()
                                }
                                None => String::new(),
                            };
                            format!(" ({capitalized})")
                        })
                        .unwrap_or_default();
                    let hub_note = c
                        .hub_qualified_name
                        .as_deref()
                        .map(|h| format!("  hub: {h}"))
                        .unwrap_or_default();
                    output.line(&format!(
                        "    {}  {} entities{}{}",
                        c.name, c.entity_count, lang_note, hub_note
                    ));
                }
            }
        }
        Ok(_) => output.line("  Status:          ✗ not detected — run 'agent index rebuild'"),
        Err(e) => output.line(&format!("  Status:          unavailable ({e})")),
    }
    // Graduated Context Delivery budgets (sub-phase 1.8).
    let k = &loaded.config.knowledge;
    output.line("Graduated Context Delivery (GCD):");
    output.line("  Tier 1 (signatures):");
    output.line(&format!(
        "    Token budget:  {} tokens/entity",
        k.gcd_signature_max_tokens
    ));
    output.line("    Default for:   search_code, get_callers, get_dependencies");
    output.line("    Token savings: 400× vs full file delivery");
    output.line("  Tier 2 (entity bodies):");
    output.line(&format!(
        "    Token budget:  {} tokens/entity",
        k.gcd_body_max_tokens
    ));
    output.line("    Default for:   get_entity (with include_body=true)");
    output.line("    Truncation:    at token budget, with line-range note");
    output.line("  Tier 3 (full files):");
    output.line(&format!(
        "    Token budget:  {} tokens/file",
        k.gcd_file_max_tokens
    ));
    output.line("    Default for:   get_file");
    output.line("    Over-budget:   structured summary (first 50 lines + all signatures)");
    output.line("EntityCache:");
    output.line(&format!(
        "  Slot budget:   {} tokens",
        k.tool_results_slot_tokens
    ));
    output.line("  Entities held: 0 (session not started)");
    output.line("  Eviction:      LRU by access time");
    // ReadCache + file watcher status (sub-phase 1.9).
    output.line("ReadCache Status:");
    match knowledge::readcache::status_snapshot(&conn, k.read_cache_max_memory_mb) {
        Ok(status) => {
            output.line(&format!(
                "  Session:         {}",
                status.session_id.as_deref().unwrap_or("(none)")
            ));
            output.line(&format!("  Files cached:    {}", status.files_cached));
            output.line(&format!(
                "  Memory usage:    {:.1} MB of {} MB budget",
                status.memory_bytes as f64 / (1024.0 * 1024.0),
                status.max_memory_mb
            ));
            output.line(&format!("  Stale entries:   {}", status.stale_entries));
        }
        Err(e) => output.line(&format!("  Status:          unavailable ({e})")),
    }
    output.line("File Watcher:");
    output.line("  Status:          ○ not running in this command (starts with the agent session)");
    output.line(&format!(
        "  Debounce:        {}ms idle",
        k.watch_debounce_ms
    ));
    output.line(&format!("  Watching root:   {}", root.display()));
    // Schema graph (sub-phase 1.10).
    output.line("Schema Graph (SAMI):");
    let sami_tables = knowledge::sami::all_tables(&conn).unwrap_or_default();
    if sami_tables.is_empty() {
        output.line("  Status:          ○ not built — run 'agent index rebuild'");
    } else {
        let dialect: Option<String> = conn
            .query_row(
                "SELECT database_dialect FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get::<_, Option<String>>(0),
            )
            .ok()
            .flatten();
        let columns = count_rows(&conn, "SELECT COUNT(*) FROM schema_columns").unwrap_or(0);
        let constraints = count_rows(&conn, "SELECT COUNT(*) FROM schema_constraints").unwrap_or(0);
        let pks = count_rows(
            &conn,
            "SELECT COUNT(*) FROM schema_constraints WHERE constraint_type = 'PK'",
        )
        .unwrap_or(0);
        let fks = count_rows(
            &conn,
            "SELECT COUNT(*) FROM schema_constraints WHERE constraint_type = 'FK'",
        )
        .unwrap_or(0);
        let uniques = count_rows(
            &conn,
            "SELECT COUNT(*) FROM schema_constraints WHERE constraint_type = 'UNIQUE'",
        )
        .unwrap_or(0);
        let mig_total = count_rows(&conn, "SELECT COUNT(*) FROM schema_migrations").unwrap_or(0);
        let mig_applied = count_rows(
            &conn,
            "SELECT COUNT(*) FROM schema_migrations WHERE applied_at IS NOT NULL",
        )
        .unwrap_or(0);
        let drift = sami_tables.iter().filter(|t| t.has_drift).count();
        let orm_links = count_rows(
            &conn,
            "SELECT COUNT(*) FROM entity_edges WHERE edge_type = 'Migrates'",
        )
        .unwrap_or(0);
        output.line(&format!(
            "  Status:          ✓ built — {} tables",
            sami_tables.len()
        ));
        output.line(&format!(
            "  Database dialect: {}",
            dialect.as_deref().unwrap_or("unknown")
        ));
        output.line(&format!("  Columns:         {columns}"));
        output.line(&format!(
            "  Constraints:     {constraints} (PK {pks}, FK {fks}, UNIQUE {uniques})"
        ));
        output.line(&format!(
            "  Migrations:      {mig_total} files ({mig_applied} applied)"
        ));
        output.line(&format!(
            "  Schema drift:    {}",
            if drift == 0 {
                "none detected".to_string()
            } else {
                format!("{drift} table(s) flagged — see rebuild log")
            }
        ));
        output.line(&format!("  ORM models:      {orm_links} linked"));
        output.line("FK Graph:");
        output.line(&format!("  Total FK edges:  {fks}"));
        for action in [
            "CASCADE",
            "SET NULL",
            "RESTRICT",
            "SET DEFAULT",
            "NO ACTION",
        ] {
            let n = count_rows(
                &conn,
                &format!(
                    "SELECT COUNT(*) FROM schema_constraints \
                     WHERE constraint_type = 'FK' AND cascade_delete = '{action}'"
                ),
            )
            .unwrap_or(0);
            if n > 0 {
                output.line(&format!("  Cascade DELETE {action}: {n}"));
            }
        }
    }
    // DFPEP cache + verification summary (sub-phases 1.11/1.12).
    let dfpep_rows = count_rows(&conn, "SELECT COUNT(*) FROM dfpep_cache").unwrap_or(0);
    output.line("DFPEP Cache:");
    output.line(&format!("  Cached walks:    {dfpep_rows}"));
    output.line(&format!(
        "  Hub threshold:   {} references",
        k.dfpep_hub_threshold
    ));
    output.line("Verification (Stage 10):");
    match knowledge::verification::read_metadata(&conn) {
        Some(meta) => output.line(&format!(
            "  Last rebuild:    {} — {} passed, {} warnings, {} failed ({} checks)",
            meta.verification_status,
            meta.verification_passed,
            meta.verification_warnings,
            meta.verification_failed,
            meta.verification_passed + meta.verification_warnings + meta.verification_failed
        )),
        None => output.line("  Last rebuild:    no verification record (pre-1.12 index)"),
    }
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
