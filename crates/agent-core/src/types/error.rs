use std::fmt;
use std::path::PathBuf;

use super::environment::ImpossibilityDeclaration;
use super::primitives::BudgetState;

/// Unified error type for the whole agent.
///
/// No `From` impls for external errors: callers add context by hand.
#[derive(Debug, Clone)]
pub enum AgentError {
    Config {
        message: String,
        field: Option<String>,
    },
    Database {
        message: String,
        query: Option<String>,
    },
    Ollama {
        message: String,
        model: Option<String>,
        status_code: Option<u16>,
    },
    Tool {
        tool_name: String,
        stage: u8,
        message: String,
    },
    Io {
        message: String,
        path: Option<PathBuf>,
    },
    Git {
        message: String,
        operation: String,
    },
    Parse {
        message: String,
        location: Option<String>,
    },
    Validation {
        message: String,
        findings: Vec<String>,
    },
    Budget {
        state: BudgetState,
        tokens_used: u32,
        budget: u32,
    },
    Infeasible {
        declaration: Box<ImpossibilityDeclaration>,
    },
    Interrupted {
        checkpoint_exists: bool,
    },
    NotFound {
        item_type: String,
        identifier: String,
    },
    Timeout {
        operation: String,
        duration_seconds: u64,
    },
    Security {
        message: String,
        finding: String,
    },
    Internal {
        message: String,
        context: Option<String>,
    },
    Halted {
        message: String,
    },
    SessionFailed {
        message: String,
    },
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AgentError::Config { message, field } => match field {
                Some(field) => write!(f, "config error ({field}): {message}"),
                None => write!(f, "config error: {message}"),
            },
            AgentError::Database { message, query } => match query {
                Some(q) => write!(f, "database error: {message} (query: {q})"),
                None => write!(f, "database error: {message}"),
            },
            AgentError::Ollama {
                message,
                model,
                status_code,
            } => {
                write!(f, "ollama error")?;
                if let Some(m) = model {
                    write!(f, " [model {m}]")?;
                }
                if let Some(code) = status_code {
                    write!(f, " [status {code}]")?;
                }
                write!(f, ": {message}")
            }
            AgentError::Tool {
                tool_name,
                stage,
                message,
            } => write!(f, "tool {tool_name} failed at stage {stage}: {message}"),
            AgentError::Io { message, path } => match path {
                Some(p) => write!(f, "io error at {}: {message}", p.display()),
                None => write!(f, "io error: {message}"),
            },
            AgentError::Git { message, operation } => {
                write!(f, "git error during {operation}: {message}")
            }
            AgentError::Parse { message, location } => match location {
                Some(loc) => write!(f, "parse error at {loc}: {message}"),
                None => write!(f, "parse error: {message}"),
            },
            AgentError::Validation { message, findings } => {
                write!(f, "validation failed: {message}")?;
                for finding in findings {
                    write!(f, "\n  - {finding}")?;
                }
                Ok(())
            }
            AgentError::Budget {
                state,
                tokens_used,
                budget,
            } => write!(f, "budget {state}: {tokens_used} of {budget} tokens used"),
            AgentError::Infeasible { declaration } => write!(
                f,
                "task is infeasible ({}): {}",
                declaration.category, declaration.specific_constraint
            ),
            AgentError::Interrupted { checkpoint_exists } => {
                write!(
                    f,
                    "session interrupted; checkpoint exists: {checkpoint_exists}"
                )
            }
            AgentError::NotFound {
                item_type,
                identifier,
            } => write!(f, "{item_type} not found: {identifier}"),
            AgentError::Timeout {
                operation,
                duration_seconds,
            } => write!(
                f,
                "operation '{operation}' timed out after {duration_seconds}s"
            ),
            AgentError::Security { message, finding } => {
                write!(f, "security block: {message} ({finding})")
            }
            AgentError::Internal { message, context } => match context {
                Some(ctx) => write!(f, "internal error: {message} ({ctx})"),
                None => write!(f, "internal error: {message}"),
            },
            AgentError::Halted { message } => write!(f, "session halted: {message}"),
            AgentError::SessionFailed { message } => {
                write!(f, "session failed: {message}")
            }
        }
    }
}

impl std::error::Error for AgentError {}
