//! `src/managers/cua_agent/retry.rs` — T-087, ported from the Python sibling
//! harness's `server/harness/policy.py` (`RetryPolicy`/`call_with_retry`),
//! which `docs/HARNESS-ARCHITECTURE.md` (T-084) names as the highest-priority
//! gap: today one flaky local-model HTTP response (`vlm_client.rs`'s
//! `describe_screen`, wrapped by `gemma_engine.rs`/`lfm_engine.rs` into
//! `EngineError::Transport`) kills the whole run.
//!
//! **The retryable/terminal split is `EngineError`'s, not this module's** —
//! see [`EngineError::is_retryable`] on `engine.rs`, mirroring
//! `engine.py`'s `EngineError.retryable`: `Transport` (timeout, connection
//! reset, the backend momentarily unavailable) is transient and worth a
//! retry; `Malformed` (the model produced a turn this trait's callers could
//! not parse) is terminal — retrying a malformed parse burns the run's step
//! budget chasing an output shape that will not fix itself, exactly the bug
//! the task brief warns against. `call_with_retry` itself stays agnostic to
//! *what* it's retrying, same as `policy.py`'s version.
//!
//! This module intentionally does **not** duplicate what `turn_loop.rs`
//! already has: the step cap, N-consecutive-rejection abort, and per-request
//! timeout (`vlm_client.rs`'s `reqwest` `.timeout(...)`, unrelated to retry)
//! all stay exactly where they are. The one thing this *does* have to
//! compose with is cooperative cancellation: a cancel that lands while a
//! retry is sleeping must abort the sleep immediately, not wait it out — see
//! [`call_with_retry`]'s `tokio::select!` below.
//!
//! No `rand` (or any RNG) crate is a direct dependency of this crate
//! (`Cargo.toml`'s existing comments on `async-trait`/`tokio-util` flag
//! exactly this kind of unvetted-new-dependency risk, and `Cargo.lock`
//! already carries three conflicting `rand` versions transitively) — jitter
//! here uses a small self-contained splitmix64 PRNG instead, seeded from the
//! wall clock by default and from a fixed value in tests for determinism,
//! same role `policy.py`'s `random.Random` seed plays.

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::engine::EngineError;

impl EngineError {
    /// `true` for transient failures the loop's retry-with-backoff should
    /// retry; `false` (terminal) means fail on the very first attempt.
    /// Mirrors `server/harness/engine.py`'s `EngineError(retryable=...)`.
    pub fn is_retryable(&self) -> bool {
        matches!(self, EngineError::Transport(_))
    }
}

/// A splitmix64 PRNG — small, dependency-free, good enough for backoff
/// jitter (not used for anything security-sensitive). Deterministic given a
/// seed, so tests can assert exact delays the same way
/// `test_retry_backoff.py` does with `random.Random(0)`.
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Self {
        Self(seed)
    }

    /// Seeded from the wall clock — "don't care about the exact sequence,
    /// just don't lock-step with another process" (`policy.py`'s own
    /// reasoning for why jitter exists at all).
    pub fn from_entropy() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        Self(nanos ^ 0x9E3779B97F4A7C15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    /// Uniform float in `[0, 1)`.
    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[derive(Debug, Clone)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
    pub jitter: Duration,
}

impl Default for RetryPolicy {
    /// Same defaults as `policy.py::RetryPolicy`: 3 attempts, 250ms base,
    /// 4s cap, up to 100ms jitter.
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay: Duration::from_millis(250),
            max_delay: Duration::from_secs(4),
            jitter: Duration::from_millis(100),
        }
    }
}

impl RetryPolicy {
    /// `attempt` is 0-indexed (the delay *before* retry number `attempt+1`).
    /// Exponential: `base * 2**attempt`, capped at `max_delay`, plus uniform
    /// jitter in `[0, jitter)` — identical formula to `policy.py`'s
    /// `delay_for`, so `[0.1, 0.2, 0.4, 0.8, 1.0]` (capped, not `1.6`) for
    /// `base=0.1, max=1.0, jitter=0` at attempts `0..5` matches exactly, same
    /// as `test_backoff_delay_grows_exponentially_and_is_capped`.
    pub fn delay_for(&self, attempt: u32, rng: &mut Rng) -> Duration {
        let factor = 1u32.checked_shl(attempt).unwrap_or(u32::MAX);
        let backoff = self
            .base_delay
            .checked_mul(factor)
            .unwrap_or(self.max_delay)
            .min(self.max_delay);
        let jitter = if self.jitter.is_zero() {
            Duration::ZERO
        } else {
            self.jitter.mul_f64(rng.next_f64())
        };
        backoff + jitter
    }
}

/// What [`call_with_retry`] settled on. Kept distinct from a bare
/// `Result<T, EngineError>` so the caller (`turn_loop.rs`) can tell "the
/// engine failed for good" apart from "a cancellation landed mid-backoff" —
/// the latter must map to `StopReason::UserAborted`, same as every other
/// cancellation check in that module, not to `TransportError`.
pub enum RetryOutcome<T> {
    Ok(T),
    /// `cancel` fired while a backoff sleep was in flight; the in-progress
    /// attempt's error is discarded — the run is stopping regardless.
    Cancelled,
    Failed(EngineError),
}

/// Calls `make_call()` (constructing a fresh future each attempt — a
/// `FnMut` factory, not a single `Future`, since `generate()` needs to be
/// invoked again from scratch on retry), retrying up to
/// `policy.max_attempts` total attempts while the error is
/// [`EngineError::is_retryable`]. Returns immediately — no retry, no sleep —
/// the moment a terminal error appears or the attempt cap is hit, per the
/// task brief's "distinguish retryable from terminal, never retry a
/// terminal failure."
///
/// `cancel` is raced against each backoff sleep: cancellation during a
/// retry delay aborts the sleep immediately rather than waiting it out, so a
/// user abort during backoff is prompt, not deferred to the next step
/// boundary.
pub async fn call_with_retry<F, Fut, T>(
    mut make_call: F,
    policy: &RetryPolicy,
    cancel: &CancellationToken,
    rng: &mut Rng,
    mut on_retry: impl FnMut(u32, Duration, &EngineError),
) -> RetryOutcome<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, EngineError>>,
{
    let mut attempt: u32 = 0;
    loop {
        match make_call().await {
            Ok(v) => return RetryOutcome::Ok(v),
            Err(e) => {
                if !e.is_retryable() || attempt + 1 >= policy.max_attempts {
                    return RetryOutcome::Failed(e);
                }
                let delay = policy.delay_for(attempt, rng);
                on_retry(attempt, delay, &e);
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = cancel.cancelled() => return RetryOutcome::Cancelled,
                }
                attempt += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn backoff_delay_grows_exponentially_and_is_capped() {
        let policy = RetryPolicy {
            max_attempts: 5,
            base_delay: Duration::from_millis(100),
            max_delay: Duration::from_secs(1),
            jitter: Duration::ZERO,
        };
        let mut rng = Rng::seeded(0);
        let delays: Vec<Duration> = (0..5).map(|a| policy.delay_for(a, &mut rng)).collect();
        assert_eq!(
            delays,
            vec![
                Duration::from_millis(100),
                Duration::from_millis(200),
                Duration::from_millis(400),
                Duration::from_millis(800),
                Duration::from_secs(1), // capped, not 1.6s
            ]
        );
    }

    fn policy(max_attempts: u32) -> RetryPolicy {
        RetryPolicy {
            max_attempts,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(5),
            jitter: Duration::ZERO,
        }
    }

    #[tokio::test]
    async fn a_transient_failure_is_retried_until_it_succeeds() {
        let calls = AtomicU32::new(0);
        let mut retries_seen = 0u32;
        let mut rng = Rng::seeded(0);
        let outcome = call_with_retry(
            || {
                let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                async move {
                    if n < 3 {
                        Err(EngineError::Transport("transient".into()))
                    } else {
                        Ok("ok")
                    }
                }
            },
            &policy(5),
            &CancellationToken::new(),
            &mut rng,
            |_attempt, _delay, _e| retries_seen += 1,
        )
        .await;
        assert!(matches!(outcome, RetryOutcome::Ok("ok")));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!(retries_seen, 2); // two retries before the third, successful attempt
    }

    #[tokio::test]
    async fn a_terminal_failure_is_never_retried() {
        let calls = AtomicU32::new(0);
        let mut retries_seen = 0u32;
        let mut rng = Rng::seeded(0);
        let outcome = call_with_retry(
            || {
                calls.fetch_add(1, Ordering::SeqCst);
                async move { Err::<(), _>(EngineError::Malformed("bad output".into())) }
            },
            &policy(5),
            &CancellationToken::new(),
            &mut rng,
            |_attempt, _delay, _e| retries_seen += 1,
        )
        .await;
        assert!(matches!(
            outcome,
            RetryOutcome::Failed(EngineError::Malformed(_))
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1); // no retry at all
        assert_eq!(retries_seen, 0);
    }

    #[tokio::test]
    async fn retries_are_capped_at_max_attempts() {
        let calls = AtomicU32::new(0);
        let mut retries_seen = 0u32;
        let mut rng = Rng::seeded(0);
        let outcome = call_with_retry(
            || {
                calls.fetch_add(1, Ordering::SeqCst);
                async move { Err::<(), _>(EngineError::Transport("transient".into())) }
            },
            &policy(3),
            &CancellationToken::new(),
            &mut rng,
            |_attempt, _delay, _e| retries_seen += 1,
        )
        .await;
        assert!(matches!(
            outcome,
            RetryOutcome::Failed(EngineError::Transport(_))
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!(retries_seen, 2);
    }

    #[tokio::test]
    async fn cancellation_during_backoff_aborts_promptly_instead_of_sleeping_out_the_delay() {
        let calls = AtomicU32::new(0);
        let cancel = CancellationToken::new();
        let mut rng = Rng::seeded(0);
        // A long delay that would time out the test if `call_with_retry`
        // actually slept it out instead of racing the cancel token.
        let slow_policy = RetryPolicy {
            max_attempts: 5,
            base_delay: Duration::from_secs(30),
            max_delay: Duration::from_secs(30),
            jitter: Duration::ZERO,
        };
        let outcome = call_with_retry(
            || {
                let n = calls.fetch_add(1, Ordering::SeqCst);
                let cancel = cancel.clone();
                async move {
                    if n == 0 {
                        cancel.cancel(); // fires once the first attempt's error is in hand
                        Err::<(), _>(EngineError::Transport("transient".into()))
                    } else {
                        panic!("should not be called again after cancellation");
                    }
                }
            },
            &slow_policy,
            &cancel,
            &mut rng,
            |_attempt, _delay, _e| {},
        )
        .await;
        assert!(matches!(outcome, RetryOutcome::Cancelled));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
