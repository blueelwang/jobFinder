//! AI 错误分类与安全错误对象（SPEC-ai-gateway 第 3.2 节）。
//!
//! 铁律：`AiError` 的 `Display` / `Debug` 绝不包含明文 API Key；
//! 只把稳定的机器可读 `code()` 传给 UI，由 UI 翻译为人话提示与操作按钮。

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

    /// 按 HTTP 状态码做默认分类。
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

    /// 结合 HTTP 状态码与响应体关键词进行精准归类（覆盖国内/国外服务商差异）。
    pub fn from_http_response(status: u16, body: &str) -> Self {
        let lower = body.to_lowercase();

        // 优先识别余额不足（部分服务商用 400/403/429 返回余额不足）
        if status == 402
            || lower.contains("insufficient_quota")
            || lower.contains("insufficient_balance")
            || lower.contains("insufficient balance")
            || lower.contains("arrearage")
            || lower.contains("credit balance is too low")
            || body.contains("余额不足")
            || body.contains("欠费")
        {
            return Self::InsufficientBalance;
        }

        if lower.contains("invalid_api_key")
            || lower.contains("authentication_error")
            || lower.contains("api_key_invalid")
            || lower.contains("api key not valid")
        {
            return Self::Auth;
        }

        if lower.contains("model_not_found")
            || lower.contains("does not exist")
            || lower.contains("not_found_error")
        {
            return Self::ModelNotFound;
        }

        if lower.contains("rate_limit") || lower.contains("too many requests") {
            return Self::RateLimited;
        }

        if lower.contains("content_filter")
            || lower.contains("safety")
            || lower.contains("data_inspection_failed")
        {
            return Self::ContentFiltered;
        }

        Self::from_http_status(status)
    }
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{kind:?}: {detail}")]
pub struct AiError {
    pub kind: AiErrorKind,
    pub detail: String,
    pub status: Option<u16>,
}

impl AiError {
    pub fn new(kind: AiErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: truncate_detail(&detail.into()),
            status: None,
        }
    }

    pub fn from_http(status: u16, body: &str) -> Self {
        let kind = AiErrorKind::from_http_response(status, body);
        let detail = extract_error_message(body).unwrap_or_else(|| format!("HTTP {status}"));
        Self {
            kind,
            detail: truncate_detail(&detail),
            status: Some(status),
        }
    }

    pub fn code(&self) -> &'static str {
        self.kind.code()
    }
}

fn extract_error_message(body: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    val.pointer("/error/message")
        .or_else(|| val.pointer("/message"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn truncate_detail(s: &str) -> String {
    const MAX_CHARS: usize = 240;
    let mut out: String = s.chars().take(MAX_CHARS).collect();
    if s.chars().count() > MAX_CHARS {
        out.push('…');
    }
    out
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
    fn classifies_provider_specific_balance_errors() {
        assert_eq!(
            AiErrorKind::from_http_response(
                429,
                r#"{"error":{"code":"insufficient_quota","message":"You exceeded your current quota"}}"#
            ),
            InsufficientBalance
        );
        assert_eq!(
            AiErrorKind::from_http_response(
                400,
                r#"{"error":{"type":"invalid_request_error","message":"Your credit balance is too low"}}"#
            ),
            InsufficientBalance
        );
        assert_eq!(
            AiErrorKind::from_http_response(400, r#"{"code":"Arrearage","message":"账户欠费"}"#),
            InsufficientBalance
        );
        assert_eq!(
            AiErrorKind::from_http_response(403, r#"{"message":"账户余额不足，请充值"}"#),
            InsufficientBalance
        );
    }

    #[test]
    fn classifies_auth_model_and_filter_from_body() {
        assert_eq!(
            AiErrorKind::from_http_response(400, r#"{"error":{"message":"API key not valid"}}"#),
            Auth
        );
        assert_eq!(
            AiErrorKind::from_http_response(
                400,
                r#"{"error":{"code":"model_not_found","message":"model does not exist"}}"#
            ),
            ModelNotFound
        );
        assert_eq!(
            AiErrorKind::from_http_response(400, r#"{"error":{"code":"data_inspection_failed"}}"#),
            ContentFiltered
        );
    }

    #[test]
    fn from_http_extracts_message_and_preserves_status() {
        let err = AiError::from_http(401, r#"{"error":{"message":"Incorrect API key provided"}}"#);
        assert_eq!(err.kind, Auth);
        assert_eq!(err.code(), "ai.auth");
        assert_eq!(err.status, Some(401));
        assert_eq!(err.detail, "Incorrect API key provided");
    }
}
