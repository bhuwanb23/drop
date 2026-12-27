use agent_core::types::AgentError;
use clap::{Args, CommandFactory};

use crate::cli::Cli;

const LONG_ABOUT: &str = "Generate shell completion scripts.\n\n\
Examples:\n  \
agent completions bash > agent.bash\n  \
agent completions powershell | Out-File agent.ps1";

#[derive(Debug, Args)]
#[command(long_about = LONG_ABOUT)]
pub struct CompletionsArgs {
    /// Shell to generate completions for.
    #[arg(value_enum)]
    pub shell: clap_complete::Shell,
}

pub fn execute(args: CompletionsArgs) -> Result<(), AgentError> {
    let mut cmd = Cli::command();
    let name = cmd.get_name().to_string();
    clap_complete::generate(args.shell, &mut cmd, name, &mut std::io::stdout());
    Ok(())
}
