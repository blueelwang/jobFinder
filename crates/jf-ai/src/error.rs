//! AI 错误分类（ARCHITECTURE 6.3）。只把稳定的错误码传给 UI，由 UI 转换成人话提示。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiErrorKind {
    Auth,
    InsufficientBalance,
    ModelNotFound,
    RateLimited,
    Network,
    Timeout,
    ServerError,
    InvalidResponse,
    ContentFiltered,
}

impl AiErrorKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::Auth => "ai.auth",
            Self::InsufficientBalance => "ai.insufficient_balance",
            Self::ModelNotFound => "ai.model_not_found",
            Self::RateLimited => "ai.rate_limited",
            Self::Network => "ai.network",
            Self::Timeout => "ai.timeout",
            Self::ServerError => "ai.server_error",
            Self::InvalidResponse => "ai.invalid_response",
            Self::ContentFiltered => "ai.content_filtered",
        }
    }

    /// 按 HTTP 状态码做默认分类。各适配器可在此基础上结合响应体细化
    /// （例如部分服务商用 400 / 403 表示余额不足）。
    pub fn from_http_status(status: u16) -> Self {
        match status {
            401 | 403 => Self::Auth,
            402 => Self::InsufficientBalance,
            404 => Self::ModelNotFound,
            408 => Self::Timeout,
            429 => Self::RateLimited,
            500..=599 => Self::ServerError,
            _ => Self::InvalidResponse,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AiErrorKind::*;
    use super::*;

    #[test]
    fn maps_common_status_codes() {
        assert_eq!(AiErrorKind::from_http_status(401), Auth);
        assert_eq!(AiErrorKind::from_http_status(402), InsufficientBalance);
        assert_eq!(AiErrorKind::from_http_status(404), ModelNotFound);
        assert_eq!(AiErrorKind::from_http_status(429), RateLimited);
        assert_eq!(AiErrorKind::from_http_status(503), ServerError);
        assert_eq!(AiErrorKind::from_http_status(418), InvalidResponse);
    }

    #[test]
    fn codes_are_namespaced() {
        assert_eq!(InsufficientBalance.code(), "ai.insufficient_balance");
    }
}
