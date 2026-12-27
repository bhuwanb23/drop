use std::fs;
use std::path::PathBuf;

use agent_core::config;
use agent_core::types::{AgentError, Phase};
use clap::{Args, ValueEnum};

use crate::cli::GlobalArgs;
use crate::output::Output;

const LONG_ABOUT: &str = "Run a task in a new session, or resume a halted session.\n\n\
Without a task, interactive mode asks for one. --ci needs a task, --task-file, or --resume.\n\n\
Examples:\n  \
agent run \"fix the auth bug\"\n  \
agent --ci run --task-file task.md\n  \
agent run --resume 1b2c3d4e-0000-0000-0000-000000000000";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StartPhase {
    Orient,
    Plan,
    Execute,
    Verify,
}

impl From<StartPhase> for Phase {
    fn from(value: StartPhase) -> Self {
        match value {
            StartPhase::Orient => Phase::Orient,
            StartPhase::Plan => Phase::Plan,
            StartPhase::Execute => Phase::Execute,
            StartPhase::Verify => Phase::Verify,
        }
    }
}

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct RunArgs {
    /// Task description. Omit in interactive mode.
    #[arg(value_name = "TASK")]
    pub task: Option<String>,

    /// Read the task description from a plain text file.
    #[arg(long, value_name = "PATH", conflicts_with = "task")]
    pub task_file: Option<PathBuf>,

    /// Resume a halted session by id.
    #[arg(
        long,
        value_name = "SESSION_ID",
        conflicts_with_all = ["task", "task_file"]
    )]
    pub resume: Option<String>,

    /// Force a model tier for the whole session.
    #[arg(long, value_name = "TIER", value_parser = clap::value_parser!(u8).range(1..=3))]
    pub model_tier_override: Option<u8>,

    /// Run ORIENT and PLAN, show the plan, then stop without edits.
    #[arg(long)]
    pub dry_run: bool,

    /// Start from this phase instead of ORIENT.
    #[arg(long, value_enum)]
    pub phase: Option<StartPhase>,

    /// Limit the EXECUTE phase to N turns (1-100).
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=100))]
    pub max_turns: Option<u8>,
}

pub fn execute(args: RunArgs, global: GlobalArgs) -> Result<(), AgentError> {
    let output = Output::from_global(&global);

    // Step 1: argument coherence.
    if global.ci && args.task.is_none() && args.task_file.is_none() && args.resume.is_none() {
        return Err(AgentError::Config {
            message: "--ci mode requires a task description, --task-file, or --resume".into(),
            field: Some("task".into()),
        });
    }

    // Step 2: project root was resolved in main.
    let root = &global.resolved_project_root;
    output.debug(&format!("project root: {}", root.display()));

    // Step 3: config loading.
    let loaded = config::load_project(root, cfg!(feature = "browser"), config::axe_in_path())
        .map_err(|e| AgentError::Config {
            message: e.to_string(),
            field: None,
        })?;
    for warning in &loaded.warnings {
        output.warn(warning);
    }
    output.debug(&format!(
        "config source: {}",
        loaded
            .config_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "defaults".into())
    ));

    // Step 4: .agent/ directories (load_project ensures them).
    // Step 5: print the stub message.
    if let Some(session_id) = &args.resume {
        output.line(&format!(
            "Session would resume session '{session_id}'. Implementation pending Phase 3."
        ));
        return Ok(());
    }

    let task = if let Some(path) = &args.task_file {
        let text = fs::read_to_string(path).map_err(|e| AgentError::Io {
            message: e.to_string(),
            path: Some(path.clone()),
        })?;
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Err(AgentError::Config {
                message: format!("task file is empty: {}", path.display()),
                field: Some("task_file".into()),
            });
        }
        trimmed
    } else if let Some(task) = &args.task {
        let trimmed = task.trim().to_string();
        if trimmed.is_empty() {
            return Err(AgentError::Config {
                message: "task description is empty".into(),
                field: Some("task".into()),
            });
        }
        trimmed
    } else {
        let answer = output.read_line("Task:")?;
        if answer.is_empty() {
            return Err(AgentError::Config {
                message: "task description is empty".into(),
                field: Some("task".into()),
            });
        }
        answer
    };

    let phase: Phase = args.phase.map(Phase::from).unwrap_or(Phase::Orient);
    output.debug(&format!(
        "phase={phase} dry_run={} tier_override={:?} max_turns_override={:?}",
        args.dry_run, args.model_tier_override, args.max_turns
    ));

    if args.dry_run {
        output.line(&format!(
            "Session would start for task: '{task}'. Dry run would stop after PLAN. Implementation pending Phase 3."
        ));
        return Ok(());
    }

    // CI mode has no TUI. In an interactive terminal, start the skeleton.
    if global.ci {
        output.line(&format!(
            "Session would start for task: '{task}'. Implementation pending Phase 3."
        ));
        return Ok(());
    }

    crate::tui::run(&task)
}
