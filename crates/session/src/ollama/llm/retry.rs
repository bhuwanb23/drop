//! Retry policy (sub-phase 2.3): truncated exponential backoff with
//! deterministic jitter. No `rand` dependency — the jitter seed derives
//! from the request id + attempt + wall clock, which decorrelates
//! concurrent calls while staying reproducible per (request, attempt).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use super::error::LLMError;

/// Hard ceiling for any single backoff delay.
pub(crate) const MAX_BACKOFF_MS: u64 = 30_000;

fn xorshift64(mut state: u64) -> u64 {
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    state
}

/// Delay before retry `attempt` (1-based): `base × 2^(attempt-1)`,
/// truncated to [`MAX_BACKOFF_MS`], jittered by ×[0.75, 1.25) in integer
/// per-mille so results are platform-identical.
pub(crate) fn backoff_delay_ms(attempt: u32, base_ms: u64, seed: u64) -> u64 {
    let exponent = attempt.saturating_sub(1).min(16);
    let scaled = base_ms.saturating_mul(1u64 << exponent).min(MAX_BACKOFF_MS);
    let mixed = xorshift64(seed ^ u64::from(attempt).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let per_mille = 750 + (mixed >> 11) % 500;
    scaled * per_mille / 1000
}

/// Seed for the jitter of one retry: mixes the request id bytes, the
/// attempt number, and the current time.
pub(crate) fn retry_seed(request_id: &Uuid, attempt: u32) -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
        .unwrap_or(0);
    let mut seed = nanos ^ u64::from(attempt).wrapping_mul(0xD1B5_4A32_D192_ED03);
    for byte in request_id.as_bytes() {
        seed = xorshift64(seed ^ u64::from(*byte));
    }
    if seed == 0 {
        0x2545_F491_4F6C_DD1D
    } else {
        seed
    }
}

pub(crate) enum RetryDecision {
    Retry,
    Exhausted,
    Fatal,
}

pub(crate) fn retry_decision(
    err: &LLMError,
    forwarded: bool,
    retry_count: u32,
    max_retries: u32,
) -> RetryDecision {
    if forwarded || !err.retryable_pre_token() {
        RetryDecision::Fatal
    } else if retry_count < max_retries {
        RetryDecision::Retry
    } else {
        RetryDecision::Exhausted
    }
}

pub(crate) fn millis_u64(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
