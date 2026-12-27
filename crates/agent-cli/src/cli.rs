use std::path::PathBuf;

use agent_core::config;
use agent_core::types::AgentError;
use clap::{Args, Parser, Subcommand};

use crate::commands::{completions, session as session_cmd};
use crate::commands::{config as config_cmd, index as index_cmd, run as run_cmd};

const LONG_ABOUT: &str = "Local-first coding agent driven by a phased harness.\n\n\
Four commands shape a session: ORIENT, PLAN, EXECUTE, VERIFY.\n\n\
Examples:\n  \
agent run \"fix the auth bug\"\n  \
agent --verbose run --dry-run \"refactor config loader\"\n  \
agent session list --status HALTED\n  \
agent config init\n  \
agent index status";

#[derive(Debug, Parser)]
#[command(
    name = "agent",
    version,
    about = "Local-first coding agent with a phased harness.",
    long_about = LONG_ABOUT,
    propagate_version = true
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalArgs,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Args, Clone)]
pub struct GlobalArgs {
    /// Show verbose debug output.
    #[arg(short = 'v', long, global = true)]
    pub verbose: bool,

    /// Run non-interactive for CI. No TUI, no prompts, structured output.
    #[arg(long, global = true)]
    pub ci: bool,

    /// Disable ANSI color codes.
    #[arg(long, global = true)]
    pub no_color: bool,

    /// Override project root detection.
    #[arg(long, global = true, env = "AGENT_PROJECT_ROOT", value_name = "PATH")]
    pub project_root: Option<PathBuf>,

    /// Project root resolved in main before dispatch.
    #[arg(skip)]
    pub resolved_project_root: PathBuf,
}

impl GlobalArgs {
    /// Apply environment variable conventions to global flags.
    pub fn apply_env(&mut self) {
        if env_non_empty("AGENT_VERBOSE") {
            self.verbose = true;
        }
        if env_non_empty("AGENT_CI") || env_truthy("CI") {
            self.ci = true;
        }
        if env_non_empty("NO_COLOR") {
            self.no_color = true;
        }
        if !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
            self.no_color = true;
            self.ci = true;
        }
    }

    /// Resolve the project root once. Uses `--project-root` or walks up to `.git`.
    pub fn resolve_root(&mut self) -> Result<(), AgentError> {
        if let Some(root) = &self.project_root {
            if !root.exists() {
                return Err(AgentError::Config {
                    message: format!("--project-root path does not exist: {}", root.display()),
                    field: Some("project_root".into()),
                });
            }
            self.resolved_project_root = root.clone();
            return Ok(());
        }

        let cwd = std::env::current_dir().map_err(|e| AgentError::Io {
            message: e.to_string(),
            path: None,
        })?;
        match config::find_project_root(&cwd) {
            Some(root) => {
                self.resolved_project_root = root;
                Ok(())
            }
            None => Err(AgentError::Config {
                message: "No git repository found. Run `git init` to initialize one, or navigate to an existing repository.".into(),
                field: None,
            }),
        }
    }
}

fn env_non_empty(name: &str) -> bool {
    std::env::var(name).map(|v| !v.is_empty()).unwrap_or(false)
}

fn env_truthy(name: &str) -> bool {
    std::env::var(name)
        .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run a task in a new or resumed session.
    ///
    /// Examples:
    ///   agent run "fix the auth bug"
    ///   agent --ci run --task-file task.md
    Run(run_cmd::RunArgs),
    /// Inspect and manage sessions.
    Session(session_cmd::SessionArgs),
    /// Initialize, validate, and inspect configuration.
    Config(config_cmd::ConfigArgs),
    /// Manage the knowledge graph index.
    Index(index_cmd::IndexArgs),
    /// Generate shell completions (developer tool).
    #[command(hide = true)]
    Completions(completions::CompletionsArgs),
}

pub fn dispatch(cli: Cli) -> Result<(), AgentError> {
    let global = cli.global;
    match cli.command {
        Command::Run(args) => run_cmd::execute(args, global),
        Command::Session(args) => session_cmd::execute(args, global),
        Command::Config(args) => config_cmd::execute(args, global),
        Command::Index(args) => index_cmd::execute(args, global),
        Command::Completions(args) => completions::execute(args),
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::{Cli, Command};

    #[test]
    fn commands_and_global_flags_parse() {
        let cli = Cli::try_parse_from(["agent", "--ci", "--verbose", "run", "test task"]).unwrap();
        assert!(cli.global.ci && cli.global.verbose);
        assert!(
            matches!(cli.command, Command::Run(ref args) if args.task.as_deref() == Some("test task"))
        );

        assert!(Cli::try_parse_from(["agent", "session", "list"]).is_ok());
        assert!(Cli::try_parse_from(["agent", "config", "init"]).is_ok());
        assert!(Cli::try_parse_from(["agent", "config", "validate"]).is_ok());
        assert!(Cli::try_parse_from(["agent", "index", "status"]).is_ok());
        assert!(Cli::try_parse_from(["agent", "index", "rebuild", "--workers", "2"]).is_ok());
    }

    #[test]
    fn conflicting_run_arguments_are_rejected() {
        assert!(Cli::try_parse_from(["agent", "run", "task", "--resume", "abc"]).is_err());
        assert!(Cli::try_parse_from(["agent", "run", "task", "--task-file", "x"]).is_err());
        assert!(Cli::try_parse_from(["agent", "foo"]).is_err());
    }
}
