use agent_core::types::AgentError;
use clap::{Args, Subcommand};

use super::run::StartPhase;
use super::session_list::{self, ListArgs};
use crate::cli::GlobalArgs;
use crate::output::Output;

const LONG_ABOUT: &str = "Inspect and manage agent sessions.\n\n\
Examples:\n  \
agent session list\n  \
agent session show 1b2c3d4e\n  \
agent session resume last";

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct SessionArgs {
    #[command(subcommand)]
    pub command: SessionCommand,
}

#[derive(Debug, Subcommand)]
pub enum SessionCommand {
    /// List sessions, most recent first.
    List(ListArgs),
    /// Show details for one session.
    Show(ShowArgs),
    /// Resume a HALTED session (wrapper for `agent run --resume`).
    Resume(ResumeArgs),
    /// Delete a session and its data.
    Delete(DeleteArgs),
}

const SHOW_ABOUT: &str = "Show full details for one session.\n\n\
Examples:\n  \
agent session show 1b2c3d4e\n  \
agent session show 1b2c3d4e --json --full-trace";

#[derive(Debug, Args)]
#[command(long_about = SHOW_ABOUT)]
pub struct ShowArgs {
    /// Full UUID or unique prefix.
    #[arg(value_name = "SESSION_ID")]
    pub session_id: String,

    /// Show the complete action trace instead of the last 20 entries.
    #[arg(long)]
    pub full_trace: bool,

    /// Output the full session record as JSON.
    #[arg(long)]
    pub json: bool,
}

const RESUME_ABOUT: &str = "Resume a HALTED session.\n\n\
The id `last` picks the most recently halted session.\n\n\
Examples:\n  \
agent session resume last\n  \
agent session resume 1b2c3d4e --phase execute";

#[derive(Debug, Args)]
#[command(long_about = RESUME_ABOUT)]
pub struct ResumeArgs {
    /// Session id or `last`.
    #[arg(value_name = "SESSION_ID")]
    pub session_id: String,

    /// Force a model tier for the whole session.
    #[arg(long, value_name = "TIER", value_parser = clap::value_parser!(u8).range(1..=3))]
    pub model_tier_override: Option<u8>,

    /// Run ORIENT and PLAN, then stop without edits.
    #[arg(long)]
    pub dry_run: bool,

    /// Resume from this phase.
    #[arg(long, value_enum)]
    pub phase: Option<StartPhase>,

    /// Limit the EXECUTE phase to N turns (1-100).
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=100))]
    pub max_turns: Option<u8>,
}

const DELETE_ABOUT: &str = "Delete a session and all session-scoped data.\n\n\
Examples:\n  \
agent session delete 1b2c3d4e\n  \
agent session delete all --status FAILED --force";

#[derive(Debug, Args)]
#[command(long_about = DELETE_ABOUT)]
pub struct DeleteArgs {
    /// Session id or `all`.
    #[arg(value_name = "SESSION_ID")]
    pub target: String,

    /// Filter for `all` by status. Repeat for more statuses.
    #[arg(long = "status", value_name = "STATUS")]
    pub statuses: Vec<String>,

    /// Skip the confirmation prompt.
    #[arg(long)]
    pub force: bool,
}

pub fn execute(args: SessionArgs, global: GlobalArgs) -> Result<(), AgentError> {
    let output = Output::from_global(&global);
    match args.command {
        SessionCommand::List(list) => session_list::execute(list, &global, &output),
        SessionCommand::Show(show) => {
            output.debug(&format!(
                "show session={} full_trace={} json={}",
                show.session_id, show.full_trace, show.json
            ));
            output.line(&format!(
                "Session show for '{}'. Implementation pending Phase 3.",
                show.session_id
            ));
            Ok(())
        }
        SessionCommand::Resume(resume) => {
            output.debug(&format!(
                "resume session={} phase={:?} dry_run={}",
                resume.session_id, resume.phase, resume.dry_run
            ));
            output.line(&format!(
                "Session resume for '{}'. Implementation pending Phase 3.",
                resume.session_id
            ));
            Ok(())
        }
        SessionCommand::Delete(delete) => {
            output.debug(&format!(
                "delete target={} force={} statuses={:?}",
                delete.target, delete.force, delete.statuses
            ));
            output.line(&format!(
                "Session delete for '{}'. Implementation pending Phase 3.",
                delete.target
            ));
            Ok(())
        }
    }
}
