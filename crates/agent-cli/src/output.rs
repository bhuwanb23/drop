use std::io::{self, IsTerminal, Write};

use agent_core::types::AgentError;
use owo_colors::OwoColorize;

use crate::cli::GlobalArgs;

#[derive(Debug, Clone, Copy)]
pub enum Color {
    Green,
    Yellow,
    Red,
    Blue,
    Cyan,
}

/// Thin output wrapper that respects mode, verbosity, and color settings.
#[derive(Debug, Clone, Copy)]
pub struct Output {
    pub verbose: bool,
    pub ci: bool,
    pub color: bool,
}

impl Output {
    pub fn from_global(global: &GlobalArgs) -> Self {
        let color = !global.no_color
            && !std::env::var("NO_COLOR")
                .map(|v| !v.is_empty())
                .unwrap_or(false)
            && io::stdout().is_terminal();
        Self {
            verbose: global.verbose,
            ci: global.ci,
            color,
        }
    }

    pub fn paint(&self, text: &str, color: Color) -> String {
        if !self.color {
            return text.to_string();
        }
        match color {
            Color::Green => text.green().to_string(),
            Color::Yellow => text.yellow().to_string(),
            Color::Red => text.red().to_string(),
            Color::Blue => text.blue().to_string(),
            Color::Cyan => text.cyan().to_string(),
        }
    }

    /// Normal user-facing line on stdout.
    pub fn line(&self, text: &str) {
        println!("{text}");
    }

    /// Verbose line on stderr. Printed only with `--verbose`.
    pub fn debug(&self, text: &str) {
        if self.verbose {
            eprintln!("{} {text}", self.paint("debug:", Color::Cyan));
        }
    }

    pub fn warn(&self, text: &str) {
        eprintln!("{} {text}", self.paint("warning:", Color::Yellow));
    }

    /// Ask yes/no. In CI mode this returns an error unless allowed.
    pub fn confirm(&self, prompt: &str, allow_ci: bool) -> Result<bool, AgentError> {
        if self.ci && !allow_ci {
            return Err(AgentError::Config {
                message: "interactive confirmation is disabled in CI mode; pass --force".into(),
                field: None,
            });
        }
        print!("{prompt} ");
        io::stdout().flush().map_err(|e| AgentError::Io {
            message: e.to_string(),
            path: None,
        })?;
        let mut answer = String::new();
        io::stdin()
            .read_line(&mut answer)
            .map_err(|e| AgentError::Io {
                message: e.to_string(),
                path: None,
            })?;
        Ok(matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"))
    }

    /// Read one line from stdin. Errors in CI mode.
    pub fn read_line(&self, prompt: &str) -> Result<String, AgentError> {
        if self.ci {
            return Err(AgentError::Config {
                message: "interactive input is disabled in CI mode".into(),
                field: None,
            });
        }
        print!("{prompt} ");
        io::stdout().flush().map_err(|e| AgentError::Io {
            message: e.to_string(),
            path: None,
        })?;
        let mut line = String::new();
        io::stdin()
            .read_line(&mut line)
            .map_err(|e| AgentError::Io {
                message: e.to_string(),
                path: None,
            })?;
        Ok(line.trim().to_string())
    }
}
