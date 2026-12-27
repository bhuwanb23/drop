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
    match knowledge::rebuild_index(root, &options) {
        Ok(stats) => {
            output.line(&format!(
                "Indexed {} entities from {}",
                stats.entities_indexed,
                root.display()
            ));
            Ok(())
        }
        Err(err) => {
            output.line(&format!(
                "Index rebuild not yet implemented (Phase 1). Would index project at: {}. ({err})",
                root.display()
            ));
            Ok(())
        }
    }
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
    Ok(())
}
