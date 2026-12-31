//! Token-bucket rate limiter (product policy: sustained 1 request/s, burst 5).

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal limiter in a private module; pub would trip unreachable_pub"
)]

use std::time::Duration;

use deezly_domain::error::ProviderError;
use tokio::sync::Mutex;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// One token bucket shared by gateway, public API, and media calls.
pub(crate) struct RateLimiter {
    rate_per_second: f64,
    burst: f64,
    state: Mutex<BucketState>,
}

struct BucketState {
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    /// Creates a limiter with a sustained rate and burst size.
    pub(crate) fn new(sustained_per_second: u32, burst: u32) -> Self {
        let rate = f64::from(sustained_per_second.max(1));
        let burst_size = f64::from(burst.max(1));
        Self {
            rate_per_second: rate,
            burst: burst_size,
            state: Mutex::new(BucketState {
                tokens: burst_size,
                last: Instant::now(),
            }),
        }
    }

    /// Waits until one token is available, then consumes it.
    ///
    /// Returns a cancellation error when `cancel` fires while waiting.
    pub(crate) async fn acquire(&self, cancel: &CancellationToken) -> Result<(), ProviderError> {
        loop {
            if cancel.is_cancelled() {
                return Err(ProviderError::cancelled());
            }
            let wait = {
                let mut state = self.state.lock().await;
                let now = Instant::now();
                let elapsed = now.duration_since(state.last).as_secs_f64();
                state.tokens = elapsed
                    .mul_add(self.rate_per_second, state.tokens)
                    .min(self.burst);
                state.last = now;
                let wait = if state.tokens >= 1.0 {
                    state.tokens -= 1.0;
                    None
                } else {
                    let seconds = (1.0 - state.tokens) / self.rate_per_second;
                    Some(Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or(Duration::ZERO))
                };
                drop(state);
                wait
            };
            match wait {
                None => return Ok(()),
                Some(delay) if delay.is_zero() => {}
                Some(delay) => {
                    tokio::select! {
                        () = tokio::time::sleep(delay) => {}
                        () = cancel.cancelled() => return Err(ProviderError::cancelled()),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn burst_is_immediate_and_sustained_rate_paces_the_next_token() {
        let limiter = RateLimiter::new(1, 2);
        let cancel = CancellationToken::new();
        limiter.acquire(&cancel).await.expect("first token");
        limiter.acquire(&cancel).await.expect("second token");
        let start = Instant::now();
        limiter.acquire(&cancel).await.expect("third token");
        assert!(start.elapsed() >= Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_acquisition_is_cancelled() {
        let limiter = RateLimiter::new(1, 1);
        let cancel = CancellationToken::new();
        limiter.acquire(&cancel).await.expect("burst token");
        let waiting = tokio::spawn({
            let cancel = cancel.clone();
            async move {
                let limiter = RateLimiter::new(1, 1);
                // Exhaust a fresh limiter's single token, then wait.
                limiter.acquire(&cancel).await.expect("fresh token");
                limiter.acquire(&cancel).await
            }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        cancel.cancel();
        let result = waiting.await.expect("join");
        let error = result.expect_err("cancelled acquisition");
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::Unavailable
        );
        assert!(error.to_string().contains("cancel"));
    }
}
