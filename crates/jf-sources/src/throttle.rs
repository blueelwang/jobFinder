//! 本地请求节流器（PRD 4.2 数据获取约束，ARCHITECTURE 第 7.2 节）。
//!
//! 控制每个招聘平台适配器的最小请求间隔与每日请求上限，
//! 避免超出正常浏览频率；达到上限时返回 `SourceError::Throttled`。

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jf_core::ports::SourceError;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// 单个招聘平台的本地节流配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThrottleConfig {
    /// 两次页面请求之间的最小间隔（毫秒）；测试时可设为 `0`。
    pub min_interval_ms: u64,
    /// 单日最大请求次数；超过后返回 `SourceError::Throttled`。
    pub max_daily_requests: u32,
}

impl Default for ThrottleConfig {
    fn default() -> Self {
        Self {
            min_interval_ms: 3_000,
            max_daily_requests: 120,
        }
    }
}

#[derive(Debug)]
struct ThrottleState {
    day: u64,
    daily_count: u32,
    last_request: Option<Instant>,
}

#[derive(Debug)]
struct ThrottleInner {
    config: ThrottleConfig,
    state: Mutex<ThrottleState>,
}

/// 线程安全的本地节流器，按自然日（UTC）累计请求次数并强制最小间隔。
#[derive(Debug, Clone)]
pub struct RequestThrottle {
    inner: Arc<ThrottleInner>,
}

impl RequestThrottle {
    pub fn new(config: ThrottleConfig) -> Self {
        Self {
            inner: Arc::new(ThrottleInner {
                config,
                state: Mutex::new(ThrottleState {
                    day: current_utc_day(),
                    daily_count: 0,
                    last_request: None,
                }),
            }),
        }
    }

    pub fn config(&self) -> ThrottleConfig {
        self.inner.config
    }

    /// 申请一次请求配额。
    ///
    /// - 若当日请求次数已达 `max_daily_requests`，立即返回 `Err(SourceError::Throttled)`。
    /// - 若距上次请求未满 `min_interval_ms`，等待剩余间隔后放行。
    pub async fn acquire(&self) -> Result<(), SourceError> {
        let mut state = self.inner.state.lock().await;
        let today = current_utc_day();
        if state.day != today {
            state.day = today;
            state.daily_count = 0;
        }

        if state.daily_count >= self.inner.config.max_daily_requests {
            return Err(SourceError::Throttled);
        }

        if self.inner.config.min_interval_ms > 0
            && let Some(last) = state.last_request
        {
            let min_gap = Duration::from_millis(self.inner.config.min_interval_ms);
            let elapsed = last.elapsed();
            if elapsed < min_gap {
                tokio::time::sleep(min_gap - elapsed).await;
            }
        }

        state.daily_count = state.daily_count.saturating_add(1);
        state.last_request = Some(Instant::now());
        Ok(())
    }

    /// 查询当日已使用请求次数。
    pub async fn daily_count(&self) -> u32 {
        let mut state = self.inner.state.lock().await;
        let today = current_utc_day();
        if state.day != today {
            state.day = today;
            state.daily_count = 0;
        }
        state.daily_count
    }

    /// 查询当日剩余可用请求次数。
    pub async fn remaining_daily(&self) -> u32 {
        let used = self.daily_count().await;
        self.inner.config.max_daily_requests.saturating_sub(used)
    }
}

impl Default for RequestThrottle {
    fn default() -> Self {
        Self::new(ThrottleConfig::default())
    }
}

fn current_utc_day() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn allows_up_to_daily_limit_then_returns_throttled() {
        let throttle = RequestThrottle::new(ThrottleConfig {
            min_interval_ms: 0,
            max_daily_requests: 3,
        });

        assert_eq!(throttle.remaining_daily().await, 3);
        throttle.acquire().await.unwrap();
        throttle.acquire().await.unwrap();
        throttle.acquire().await.unwrap();
        assert_eq!(throttle.daily_count().await, 3);
        assert_eq!(throttle.remaining_daily().await, 0);

        let err = throttle.acquire().await.unwrap_err();
        assert!(matches!(err, SourceError::Throttled));
        assert_eq!(throttle.daily_count().await, 3);
    }

    #[tokio::test]
    async fn zero_daily_limit_throttles_immediately() {
        let throttle = RequestThrottle::new(ThrottleConfig {
            min_interval_ms: 0,
            max_daily_requests: 0,
        });
        let err = throttle.acquire().await.unwrap_err();
        assert!(matches!(err, SourceError::Throttled));
    }

    #[tokio::test]
    async fn enforces_min_interval_between_requests() {
        let throttle = RequestThrottle::new(ThrottleConfig {
            min_interval_ms: 40,
            max_daily_requests: 5,
        });

        let start = Instant::now();
        throttle.acquire().await.unwrap();
        throttle.acquire().await.unwrap();
        let elapsed = start.elapsed();

        assert!(
            elapsed >= Duration::from_millis(35),
            "expected at least ~40ms gap, got {elapsed:?}"
        );
    }

    #[tokio::test]
    async fn concurrent_tasks_share_daily_limit() {
        let throttle = RequestThrottle::new(ThrottleConfig {
            min_interval_ms: 0,
            max_daily_requests: 5,
        });

        let mut handles = Vec::new();
        for _ in 0..8 {
            let t = throttle.clone();
            handles.push(tokio::spawn(async move { t.acquire().await }));
        }

        let mut ok_count = 0usize;
        let mut throttled_count = 0usize;
        for h in handles {
            match h.await.unwrap() {
                Ok(()) => ok_count += 1,
                Err(SourceError::Throttled) => throttled_count += 1,
                Err(other) => panic!("unexpected error: {other}"),
            }
        }

        assert_eq!(ok_count, 5);
        assert_eq!(throttled_count, 3);
    }
}
