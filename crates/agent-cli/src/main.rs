use std::process::ExitCode;

use agent_core::types::AgentError;
use clap::Parser;

mod cli;
mod commands;
mod output;
mod signals;
mod tui;

use cli::{Cli, Command};
use output::Output;

fn main() -> ExitCode {
    // Developer diagnostics go to stderr only; the TUI owns stdout.
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("off"))
        .target(env_logger::Target::Stderr)
        .try_init();

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if wants_verbose_version(&raw_args) {
        println!(
            "agent {} (commit {}, built {})",
            env!("CARGO_PKG_VERSION"),
            env!("AGENT_GIT_COMMIT"),
            env!("AGENT_BUILD_DATE")
        );
        return ExitCode::SUCCESS;
    }

    let mut parsed = Cli::parse();
    signals::install();
    parsed.global.apply_env();

    let needs_root = !matches!(parsed.command, Command::Completions(_));
    if needs_root {
        if let Err(err) = parsed.global.resolve_root() {
            let output = Output::from_global(&parsed.global);
            report_error(&err, &output);
            return exit_code(&err);
        }
    }

    let output = Output::from_global(&parsed.global);
    match cli::dispatch(parsed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            report_error(&err, &output);
            exit_code(&err)
        }
    }
}

fn wants_verbose_version(args: &[String]) -> bool {
    let has_version = args.iter().any(|a| a == "--version" || a == "-V");
    if !has_version {
        return false;
    }
    let verbose_flag = args.iter().any(|a| a == "--verbose" || a == "-v");
    let env_verbose = std::env::var("AGENT_VERBOSE")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    verbose_flag || env_verbose
}

fn exit_code(err: &AgentError) -> ExitCode {
    match err {
        AgentError::Budget { .. } | AgentError::Infeasible { .. } | AgentError::Halted { .. } => {
            ExitCode::from(3)
        }
        AgentError::Interrupted { .. } => ExitCode::from(4),
        AgentError::Internal { .. } => ExitCode::from(5),
        _ => ExitCode::from(1),
    }
}

fn report_error(err: &AgentError, _output: &Output) {
    match err {
        AgentError::Config { message, field } => match field {
            Some(field) => eprintln!("Configuration error in [{field}]: {message}"),
            None => eprintln!("Configuration error: {message}"),
        },
        AgentError::Database { message, query } => {
            eprintln!("Database error: {message}");
            if _output.verbose {
                if let Some(q) = query {
                    eprintln!("  query: {q}");
                }
            }
        }
        AgentError::Ollama {
            message,
            model,
            status_code,
        } => {
            eprintln!("Ollama error: {message}");
            if *status_code == Some(404) {
                if let Some(model) = model {
                    eprintln!(
                        "Model '{model}' not found. Run 'agent config check-ollama' to see available models."
                    );
                }
            } else if message.to_lowercase().contains("connection refused")
                && !message.to_lowercase().contains("ollama serve")
            {
                eprintln!("Cannot reach Ollama. Is Ollama running? Start it with: ollama serve");
            }
        }
        AgentError::Budget {
            state,
            tokens_used,
            budget,
        } => {
            eprintln!("Task halted: budget {state} ({tokens_used}/{budget} tokens).");
            eprintln!("A checkpoint was saved. Resume with: agent session resume <session-id>");
        }
        AgentError::Infeasible { declaration } => {
            eprintln!("┌──────────────────────────────────────────────────────────┐");
            eprintln!("│ Task declared infeasible                                 │");
            eprintln!("└──────────────────────────────────────────────────────────┘");
            eprintln!("Category: {}", declaration.category);
            eprintln!("Confidence: {:?}", declaration.confidence);
            eprintln!("Constraint: {}", declaration.specific_constraint);
            eprintln!(
                "What would make it feasible: {}",
                declaration.what_would_make_feasible
            );
            eprintln!("Declared at turn: {}", declaration.declared_at_turn);
        }
        AgentError::Interrupted { checkpoint_exists } => {
            eprintln!("Session interrupted by user.");
            if *checkpoint_exists {
                eprintln!("Resume with: agent session resume <session-id>");
            }
        }
        AgentError::Internal { message, context } => {
            eprintln!("Internal error: {message}");
            if let Some(ctx) = context {
                eprintln!("Context: {ctx}");
            }
            eprintln!("This is a bug. Please report it at: https://github.com/agent/issues");
            if _output.verbose {
                eprintln!("{err:?}");
            }
        }
        other => eprintln!("{other}"),
    }
}
