//! 前后端统一的稳定错误载荷（ARCHITECTURE 第 9 节，SPEC-ai-gateway 第 3.4 节）。

use jf_ai::{AiError, ProviderInfo};
use jf_core::CoreError;
use jf_core::ports::SecretError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppErrorDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub console_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_overseas_network: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{code}: {message}")]
pub struct AppErrorPayload {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Box<AppErrorDetail>>,
}

impl AppErrorPayload {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            detail: None,
        }
    }

    pub fn from_ai(err: &AiError, provider: Option<&ProviderInfo>) -> Self {
        let detail = provider.map(|p| {
            Box::new(AppErrorDetail {
                provider_id: Some(p.id.clone()),
                billing_url: Some(p.billing_url.clone()),
                console_url: Some(p.console_url.clone()),
                needs_overseas_network: Some(p.needs_overseas_network),
            })
        });
        Self {
            code: err.code().to_string(),
            message: err.detail.clone(),
            detail,
        }
    }
}

impl From<CoreError> for AppErrorPayload {
    fn from(err: CoreError) -> Self {
        Self::new(err.code(), err.to_string())
    }
}

impl From<SecretError> for AppErrorPayload {
    fn from(err: SecretError) -> Self {
        Self::new("secret.store_error", err.to_string())
    }
}
