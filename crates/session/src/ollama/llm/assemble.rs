//! Pure NDJSON accumulation for one streaming attempt (sub-phase 2.3):
//! folds each decoded `/api/chat` line into text / tool-call state. No IO —
//! the attempt loop owns forwarding, grouping, and retries.

use serde_json::Value;
use uuid::Uuid;

use super::types::{DoneReason, ParsedToolCall};

/// What one NDJSON line contributed, for forwarding/grouping decisions.
#[derive(Default)]
pub(crate) struct Applied {
    pub(crate) text_piece: Option<String>,
    pub(crate) tool_calls: Vec<ParsedToolCall>,
}

/// Pure NDJSON accumulator for one attempt (reset per attempt).
#[derive(Default)]
pub(crate) struct Assembler {
    pub(crate) text: String,
    pub(crate) tool_calls: Vec<ParsedToolCall>,
    pub(crate) pending_args: Vec<(String, String)>,
    pub(crate) model_name: String,
    pub(crate) done_reason: DoneReason,
    pub(crate) prompt_tokens: u32,
    pub(crate) completion_tokens: u32,
    pub(crate) saw_counts: bool,
    pub(crate) saw_done: bool,
}

impl Assembler {
    pub(crate) fn apply(&mut self, value: &Value) -> Applied {
        let mut applied = Applied::default();
        if let Some(model) = value["model"].as_str() {
            self.model_name = model.to_string();
        }
        let message = &value["message"];
        if let Some(content) = message["content"].as_str() {
            if !content.is_empty() {
                self.text.push_str(content);
                applied.text_piece = Some(content.to_string());
            }
        }
        if let Some(calls) = message["tool_calls"].as_array() {
            for (index, call) in calls.iter().enumerate() {
                let function = &call["function"];
                let name = function["name"].as_str().unwrap_or_default().to_string();
                match &function["arguments"] {
                    Value::String(fragment) => match self.pending_args.get_mut(index) {
                        Some(slot) => slot.1.push_str(fragment),
                        None => self.pending_args.push((name, fragment.clone())),
                    },
                    Value::Null => {}
                    arguments => {
                        let parsed = ParsedToolCall {
                            call_id: Uuid::new_v4(),
                            tool_name: name,
                            arguments: arguments.clone(),
                            raw_arguments_json: arguments.to_string(),
                        };
                        self.tool_calls.push(parsed.clone());
                        applied.tool_calls.push(parsed);
                    }
                }
            }
        }
        if value["done"].as_bool().unwrap_or(false) {
            self.saw_done = true;
            if let Some(reason) = value["done_reason"].as_str() {
                self.done_reason = DoneReason::from_ollama(reason);
            }
            if let Some(prompt) = value["prompt_eval_count"].as_u64() {
                self.saw_counts = true;
                self.prompt_tokens = u32::try_from(prompt).unwrap_or(u32::MAX);
            }
            if let Some(completion) = value["eval_count"].as_u64() {
                self.saw_counts = true;
                self.completion_tokens = u32::try_from(completion).unwrap_or(u32::MAX);
            }
        }
        applied
    }
}
