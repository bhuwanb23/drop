//! Blocking TUI confirmation policy (sub-phase 3.9): elevated
//! tools raise a popup on the main thread and block the worker
//! until the user answers. Tier 2 = y/n; tier 3 (destructive
//! argument patterns) requires typing "allow". The real SCCAG
//! risk classification arrives in Phase 5+; this heuristic only
//! inspects the serialized arguments.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use agent_core::trace::{PopupKind, StateUpdate, Tracer};
use serde_json::Value;
use session::toolcall::ConfirmationPolicy;

use super::channels::ControlMessage;

const DESTRUCTIVE_PATTERNS: [&str; 5] = ["rm -rf", "drop table", "format ", "shutdown", "mkfs"];
const SUMMARY_MAX_CHARS: usize = 120;

pub struct TuiConfirmationPolicy {
    tracer: Arc<Tracer>,
    control: Arc<Mutex<mpsc::Receiver<ControlMessage>>>,
    cancel: Arc<AtomicBool>,
}

impl TuiConfirmationPolicy {
    pub fn new(
        tracer: Arc<Tracer>,
        control: Arc<Mutex<mpsc::Receiver<ControlMessage>>>,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            tracer,
            control,
            cancel,
        }
    }

    /// Tier 3 when the serialized arguments look destructive,
    /// else tier 2 (all elevated tools are at least tier 2).
    fn classify(arguments: &Value) -> u8 {
        let text = arguments.to_string().to_ascii_lowercase();
        if DESTRUCTIVE_PATTERNS
            .iter()
            .any(|pattern| text.contains(pattern))
        {
            3
        } else {
            2
        }
    }
}

impl ConfirmationPolicy for TuiConfirmationPolicy {
    fn confirm(&self, tool_name: &str, arguments: &Value) -> bool {
        let tier = Self::classify(arguments);
        let args_text = arguments.to_string();
        let summary: String = format!("{tool_name} {args_text}")
            .chars()
            .take(SUMMARY_MAX_CHARS)
            .collect();
        self.tracer.send_state(StateUpdate::PopupRequest {
            kind: PopupKind::ConfirmCommand {
                command: summary,
                tier,
            },
        });
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                return false;
            }
            let message = {
                let guard = self.control.lock().unwrap_or_else(|p| p.into_inner());
                guard.try_recv()
            };
            match message {
                Ok(ControlMessage::PopupConfirmed) => return true,
                Ok(ControlMessage::PopupDenied) => return false,
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        }
    }
}
