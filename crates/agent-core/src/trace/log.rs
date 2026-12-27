//! Human-readable log entries sent to the TUI log panel.

use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::types::{Severity, TraceId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LogTag {
    Tool,
    Result,
    Fail,
    Sim,
    Eil,
    Bard,
    Budget,
    Phase,
    Info,
    Warn,
    Error,
}

impl LogTag {
    pub fn tag(self) -> &'static str {
        match self {
            LogTag::Tool => "TOOL",
            LogTag::Result => "RESULT",
            LogTag::Fail => "FAIL",
            LogTag::Sim => "SIM",
            LogTag::Eil => "EIL",
            LogTag::Bard => "BARD",
            LogTag::Budget => "BUDGET",
            LogTag::Phase => "PHASE",
            LogTag::Info => "INFO",
            LogTag::Warn => "WARN",
            LogTag::Error => "ERROR",
        }
    }
}

impl fmt::Display for LogTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.tag())
    }
}

/// One line in the TUI log panel. Ephemeral, display-only data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: DateTime<Utc>,
    pub tag: LogTag,
    /// One-line message, trimmed for display.
    pub message: String,
    /// Full content for the verbose or click-to-expand view.
    pub full_content: Option<String>,
    pub trace_id: TraceId,
    pub severity: Severity,
    /// Hidden when verbose mode is off.
    pub verbose_only: bool,
}

impl LogEntry {
    pub fn new(tag: LogTag, message: impl Into<String>) -> Self {
        Self {
            timestamp: Utc::now(),
            tag,
            message: message.into(),
            full_content: None,
            trace_id: TraceId::new(),
            severity: Severity::Info,
            verbose_only: false,
        }
    }

    pub fn with_timestamp(mut self, timestamp: DateTime<Utc>) -> Self {
        self.timestamp = timestamp;
        self
    }

    pub fn with_full_content(mut self, content: impl Into<String>) -> Self {
        self.full_content = Some(content.into());
        self
    }

    pub fn with_trace_id(mut self, trace_id: TraceId) -> Self {
        self.trace_id = trace_id;
        self
    }

    pub fn with_severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    pub fn with_verbose_only(mut self, verbose_only: bool) -> Self {
        self.verbose_only = verbose_only;
        self
    }

    /// True when this entry should appear for the current verbose flag.
    pub fn visible(&self, verbose: bool) -> bool {
        verbose || !self.verbose_only
    }
}
