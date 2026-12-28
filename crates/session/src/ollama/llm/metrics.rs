//! Per-client call-performance counters (sub-phase 2.3). Updated by the
//! streaming producer exactly once per completed call; read via
//! `LLMClient::metrics()`.

use super::types::DoneReason;

/// Mutable counters guarded by `Arc<Mutex<..>>` inside `LLMClient`.
#[derive(Debug, Default)]
pub struct CallMetrics {
    pub total_calls: u32,
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_retries: u32,
    pub calls_with_tool_calls: u32,
    pub calls_text_only: u32,
    pub ttft_sum_ms: u64,
    pub stream_sum_ms: u64,
}

impl CallMetrics {
    /// Fold one finished call into the counters.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        prompt_tokens: u32,
        completion_tokens: u32,
        retry_count: u32,
        tool_call_count: usize,
        done_reason: DoneReason,
        first_token_latency_ms: u64,
        stream_duration_ms: u64,
    ) {
        self.total_calls += 1;
        self.total_prompt_tokens += u64::from(prompt_tokens);
        self.total_completion_tokens += u64::from(completion_tokens);
        self.total_retries += retry_count;
        if tool_call_count > 0 {
            self.calls_with_tool_calls += 1;
        } else if done_reason != DoneReason::Error {
            self.calls_text_only += 1;
        }
        self.ttft_sum_ms += first_token_latency_ms;
        self.stream_sum_ms += stream_duration_ms;
    }

    pub fn snapshot(&self) -> CallMetricsSnapshot {
        let calls = u64::from(self.total_calls);
        CallMetricsSnapshot {
            total_calls: self.total_calls,
            total_prompt_tokens: self.total_prompt_tokens,
            total_completion_tokens: self.total_completion_tokens,
            total_retries: self.total_retries,
            calls_with_tool_calls: self.calls_with_tool_calls,
            calls_text_only: self.calls_text_only,
            avg_first_token_latency_ms: if calls > 0 {
                self.ttft_sum_ms / calls
            } else {
                0
            },
            avg_stream_duration_ms: if calls > 0 {
                self.stream_sum_ms / calls
            } else {
                0
            },
        }
    }
}

/// Immutable point-in-time view of `CallMetrics` with averages resolved.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CallMetricsSnapshot {
    pub total_calls: u32,
    pub total_prompt_tokens: u64,
    pub total_completion_tokens: u64,
    pub total_retries: u32,
    pub calls_with_tool_calls: u32,
    pub calls_text_only: u32,
    pub avg_first_token_latency_ms: u64,
    pub avg_stream_duration_ms: u64,
}
