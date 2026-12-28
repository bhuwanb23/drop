//! Fake tools, gate/policy doubles, and dispatcher builders shared by
//! the sub-phase 2.4 test suites.

#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, dead_code)]

use std::path::PathBuf;
use std::sync::atomic::AtomicU32;
use std::sync::{Arc, Mutex};

use agent_core::trace::Tracer;
use agent_core::types::SessionId;
use serde_json::Value;
use session::toolcall::dispatch::{ConfirmationPolicy, TaskCompleteGate, UnmetCriterion};
use tools::{Tool, ToolContent, ToolContext, ToolError, ToolOutput};

/// Executor double: records every call's arguments, returns a canned
/// content or error, optionally appends its name to a shared order log.
pub struct RecordingTool {
    name: String,
    pub calls: Arc<Mutex<Vec<Value>>>,
    content: ToolContent,
    error: Option<ToolError>,
    order: Option<Arc<Mutex<Vec<String>>>>,
}

impl RecordingTool {
    pub fn success(name: &str, content: ToolContent) -> Self {
        Self {
            name: name.to_string(),
            calls: Arc::new(Mutex::new(Vec::new())),
            content,
            error: None,
            order: None,
        }
    }

    pub fn failing(name: &str, error: ToolError) -> Self {
        Self {
            name: name.to_string(),
            calls: Arc::new(Mutex::new(Vec::new())),
            content: ToolContent::Empty,
            error: Some(error),
            order: None,
        }
    }

    pub fn with_order(mut self, order: Arc<Mutex<Vec<String>>>) -> Self {
        self.order = Some(order);
        self
    }

    pub fn call_count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

impl Tool for RecordingTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn execute(&self, arguments: &Value, _ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        self.calls.lock().unwrap().push(arguments.clone());
        if let Some(order) = &self.order {
            order.lock().unwrap().push(self.name.clone());
        }
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        Ok(ToolOutput::new(self.name.clone(), self.content.clone()))
    }
}

/// Register a recording tool in a registry and hand back the recorder.
pub fn register_recording(
    registry: &mut session::toolcall::ToolRegistry,
    tool: RecordingTool,
) -> Arc<Mutex<Vec<Value>>> {
    let calls = tool.calls.clone();
    registry.register(Arc::new(tool) as Arc<dyn Tool>);
    calls
}

pub struct FakeGate(pub Result<(), Vec<UnmetCriterion>>);

impl TaskCompleteGate for FakeGate {
    fn check(
        &self,
        _call: &session::ollama::llm::ParsedToolCall,
        _ctx: &ToolContext,
    ) -> Result<(), Vec<UnmetCriterion>> {
        self.0.clone()
    }
}

pub struct FakePolicy(pub bool);

impl ConfirmationPolicy for FakePolicy {
    fn confirm(&self, _tool_name: &str, _arguments: &Value) -> bool {
        self.0
    }
}

pub fn fake_ctx(tracer: &Arc<Tracer>) -> ToolContext {
    ToolContext {
        session_id: SessionId::new(),
        project_root: PathBuf::from("."),
        tracer: tracer.clone(),
        turn: Arc::new(AtomicU32::new(1)),
    }
}

pub fn max_content_chars() -> usize {
    usize::try_from(super::test_config().knowledge.tool_results_slot_tokens).unwrap() * 3
}
