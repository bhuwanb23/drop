//! Wire vocabulary for model calls (sub-phase 2.3): the agent's internal
//! request/response types, converted to/from Ollama's `/api/chat` JSON by
//! the request layer and streaming handler.

use agent_core::types::Phase;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

/// Chat message role, serialized lowercase per the Ollama/OpenAI format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }
}

/// One conversation message. `tool_call_id` links a tool result to the call
/// that produced it (the wrapper-generated `ParsedToolCall::call_id`);
/// `tool_calls` carries an assistant message's tool requests (2.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub tool_calls: Vec<ParsedToolCall>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self::new(Role::System, content)
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::new(Role::User, content)
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self::new(Role::Assistant, content)
    }

    /// Assistant message that requests tool calls (content is any
    /// accompanying text, usually empty).
    pub fn assistant_tool_call(
        content: impl Into<String>,
        tool_calls: Vec<ParsedToolCall>,
    ) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            tool_call_id: None,
            tool_calls,
        }
    }

    pub fn tool(content: impl Into<String>, tool_call_id: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            content: content.into(),
            tool_call_id: Some(tool_call_id.into()),
            tool_calls: Vec::new(),
        }
    }

    fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
            tool_call_id: None,
            tool_calls: Vec::new(),
        }
    }

    /// Ollama wire format for this message.
    pub fn to_json(&self) -> Value {
        let mut object = json!({
            "role": self.role.as_str(),
            "content": self.content,
        });
        if let Some(call_id) = &self.tool_call_id {
            object["tool_call_id"] = json!(call_id);
        }
        if !self.tool_calls.is_empty() {
            let calls: Vec<Value> = self
                .tool_calls
                .iter()
                .map(|call| {
                    json!({
                        "function": {
                            "name": call.tool_name,
                            "arguments": call.arguments,
                        },
                    })
                })
                .collect();
            object["tool_calls"] = json!(calls);
        }
        object
    }
}

/// JSON-Schema primitive type tag for a tool parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParamType {
    String,
    Integer,
    Number,
    Boolean,
    Array,
    Object,
}

impl ParamType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Array => "array",
            Self::Object => "object",
        }
    }
}

/// One tool parameter definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolParam {
    pub name: String,
    pub param_type: ParamType,
    pub description: String,
    pub enum_values: Option<Vec<String>>,
    /// Inclusive integer range bounds (validation, 2.4).
    pub minimum: Option<i64>,
    pub maximum: Option<i64>,
}

impl ToolParam {
    pub fn new(
        name: impl Into<String>,
        param_type: ParamType,
        description: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            param_type,
            description: description.into(),
            enum_values: None,
            minimum: None,
            maximum: None,
        }
    }

    pub fn with_enum(mut self, values: Vec<String>) -> Self {
        self.enum_values = Some(values);
        self
    }

    pub fn with_range(mut self, minimum: i64, maximum: i64) -> Self {
        self.minimum = Some(minimum);
        self.maximum = Some(maximum);
        self
    }

    /// OpenAI-compatible property schema for this parameter.
    pub fn to_json(&self) -> Value {
        let mut object = json!({
            "type": self.param_type.as_str(),
            "description": self.description,
        });
        if let Some(values) = &self.enum_values {
            object["enum"] = json!(values);
        }
        if let Some(minimum) = self.minimum {
            object["minimum"] = json!(minimum);
        }
        if let Some(maximum) = self.maximum {
            object["maximum"] = json!(maximum);
        }
        object
    }
}

/// Tool parameter schema (`{"$schema": "object", properties, required}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolParameters {
    pub properties: Vec<ToolParam>,
    pub required: Vec<String>,
}

impl ToolParameters {
    pub fn new(properties: Vec<ToolParam>, required: Vec<String>) -> Self {
        Self {
            properties,
            required,
        }
    }

    pub fn to_json(&self) -> Value {
        let properties: serde_json::Map<String, Value> = self
            .properties
            .iter()
            .map(|param| (param.name.clone(), param.to_json()))
            .collect();
        let mut object = json!({
            "type": "object",
            "properties": properties,
        });
        if !self.required.is_empty() {
            object["required"] = json!(self.required);
        }
        object
    }
}

/// One callable tool, in the agent's internal vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: ToolParameters,
}

impl ToolDefinition {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: ToolParameters,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            parameters,
        }
    }

    /// OpenAI-compatible function-calling wire format Ollama expects.
    pub fn to_json(&self) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.parameters.to_json(),
            },
        })
    }
}

/// One structured model call. Built by the calling component (Phase 3+
/// harness); the LLMClient serializes it verbatim.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRequest {
    pub phase: Phase,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub request_id: Uuid,
    pub context_window: Option<u32>,
    /// EXECUTE-only: route to the reasoning model when available.
    /// Set by the PAMR (Phase 8); false in all current callers.
    pub prefer_reasoning: bool,
    /// Ollama `format` parameter (sub-phase 2.5): `"json"` or a JSON
    /// Schema object constraining structured output. `None` omits it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Value>,
    /// Explicit model name overriding phase routing (4.4 retry-rule
    /// tier escalation; set by the loop for one EXECUTE turn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_override: Option<String>,
}

impl ModelRequest {
    pub fn new(phase: Phase, messages: Vec<ChatMessage>) -> Self {
        Self {
            phase,
            messages,
            tools: Vec::new(),
            temperature: None,
            max_tokens: None,
            request_id: Uuid::new_v4(),
            context_window: None,
            prefer_reasoning: false,
            format: None,
            model_override: None,
        }
    }

    pub fn with_tools(mut self, tools: Vec<ToolDefinition>) -> Self {
        self.tools = tools;
        self
    }

    pub fn with_temperature(mut self, temperature: f32) -> Self {
        self.temperature = Some(temperature);
        self
    }

    /// Attach an Ollama `format` constraint (`"json"` or a schema object).
    pub fn with_format(mut self, format: Value) -> Self {
        self.format = Some(format);
        self
    }

    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }
}

/// Why a generation ended.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DoneReason {
    #[default]
    Stop,
    Length,
    ToolCall,
    Error,
}

impl DoneReason {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Length => "length",
            Self::ToolCall => "tool_call",
            Self::Error => "error",
        }
    }

    /// Map Ollama's `done_reason` string (unknown values degrade to Error
    /// handling at the call site; this maps them to Stop only for "stop").
    pub fn from_ollama(raw: &str) -> Self {
        match raw {
            "length" => Self::Length,
            "tool_call" => Self::ToolCall,
            _ => Self::Stop,
        }
    }
}

/// One tool call parsed out of a model response. `call_id` is generated by
/// the wrapper (Ollama's wire format carries none) and links the eventual
/// tool-result message back to this call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedToolCall {
    pub call_id: Uuid,
    pub tool_name: String,
    pub arguments: Value,
    pub raw_arguments_json: String,
}

/// Fully assembled result of one model call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelResponse {
    pub request_id: Uuid,
    pub text_content: String,
    pub tool_calls: Vec<ParsedToolCall>,
    pub done_reason: DoneReason,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
    pub model_name: String,
    pub stream_duration_ms: u64,
    pub first_token_latency_ms: u64,
    /// Retries performed before this response succeeded.
    pub retry_count: u32,
}

/// One event from a streaming call, as consumed by the caller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ModelChunk {
    Text(String),
    ToolCall(ParsedToolCall),
    Done,
}
