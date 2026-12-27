use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ids::SessionId;
use super::macros::str_enum;
use super::primitives::EsceLayer;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessRecord {
    pub process_id: Uuid,
    pub pid: Option<u32>,
    pub session_id: SessionId,
    pub command: String,
    pub purpose: String,
    pub status: ProcessStatus,
    pub lifecycle: ProcessLifecycle,
    pub health_check: Option<ProcessHealthCheck>,
    pub port_bindings: Vec<u16>,
    pub working_dir: PathBuf,
    pub started_at: Option<DateTime<Utc>>,
    pub stopped_at: Option<DateTime<Utc>>,
    pub exit_code: Option<i32>,
    pub last_output_lines: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProcessStatus {
    Starting,
    Running,
    Stopped,
    Crashed,
    Killed,
}

str_enum!(ProcessStatus {
    Starting => "STARTING",
    Running => "RUNNING",
    Stopped => "STOPPED",
    Crashed => "CRASHED",
    Killed => "KILLED",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProcessLifecycle {
    Transient,
    Persistent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessHealthCheck {
    pub check_type: HealthCheckType,
    pub target: String,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_result: HealthCheckResult,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HealthCheckType {
    TcpPort,
    HttpUrl,
    FileExists,
    PidAlive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HealthCheckResult {
    Healthy,
    Unhealthy,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EsceClassification {
    pub layer: EsceLayer,
    pub confidence: EsceConfidence,
    pub root_signal: String,
    pub evidence_chain: Vec<String>,
    pub edit_authorized: bool,
    pub recommended_action: String,
    pub probe_results: Vec<EsceProbeResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EsceConfidence {
    High,
    Medium,
    Low,
    Unknown,
}

str_enum!(EsceConfidence {
    High => "HIGH",
    Medium => "MEDIUM",
    Low => "LOW",
    Unknown => "UNKNOWN",
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EsceProbeResult {
    pub probe_type: String,
    pub command: String,
    pub output: String,
    pub conclusion: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeasibilityCheck {
    pub check_type: FeasibilityCheckType,
    pub phase: FeasibilityPhase,
    pub result: FeasibilityResult,
    pub evidence: Vec<String>,
    pub approaches_tried: Vec<String>,
    pub turn_number: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FeasibilityCheckType {
    Permission,
    Dependency,
    Circular,
    Resource,
    Api,
}

str_enum!(FeasibilityCheckType {
    Permission => "PERMISSION",
    Dependency => "DEPENDENCY",
    Circular => "CIRCULAR",
    Resource => "RESOURCE",
    Api => "API",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FeasibilityPhase {
    PreTask,
    Runtime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FeasibilityResult {
    Feasible,
    Infeasible,
    FeasibleWithChange { required_change: String },
    Ambiguous,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpossibilityDeclaration {
    pub category: FeasibilityCheckType,
    pub confidence: EsceConfidence,
    pub specific_constraint: String,
    pub evidence_chain: Vec<FeasibilityCheck>,
    pub approaches_tried: Vec<String>,
    pub what_would_make_feasible: String,
    pub adjacent_alternatives: Vec<String>,
    pub declared_at_turn: u32,
}
