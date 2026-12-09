//! AI 协议适配器抽象与共享 HTTP 工具（SPEC-ai-gateway 第 3.2 节）。

use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_core::Stream;

use crate::anthropic::AnthropicProvider;
use crate::error::{AiError, AiErrorKind};
use crate::gemini::GeminiProvider;
use crate::openai_compat::OpenAiCompatProvider;
use crate::registry::{Protocol, ProviderInfo};
use crate::types::{ChatChunk, ChatMessage, ChatRequest, ChatResponse, ModelOption, TestResult};

pub type ChatStream = Pin<Box<dyn Stream<Item = Result<ChatChunk, AiError>> + Send>>;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
pub const TEST_CONNECTION_TIMEOUT: Duration = Duration::from_secs(20);

#[async_trait]
pub trait AiProvider: Send + Sync {
    async fn chat(&self, req: ChatRequest) -> Result<ChatResponse, AiError>;
    fn chat_stream(&self, req: ChatRequest) -> ChatStream;
    async fn list_models(&self) -> Result<Vec<ModelOption>, AiError>;

    /// 发送极短请求验证 Key 与模型可用（PRD MC-5）。
    async fn test_connection(&self, model: &str) -> Result<TestResult, AiError> {
        let start = Instant::now();
        let req = ChatRequest {
            model: model.to_string(),
            messages: vec![ChatMessage::user("Hi, reply with OK.")],
            max_tokens: Some(16),
            temperature: Some(0.0),
            json_mode: false,
        };
        let resp = self.chat(req).await?;
        let latency_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(TestResult {
            latency_ms,
            model: if resp.model.is_empty() {
                model.to_string()
            } else {
                resp.model
            },
        })
    }
}

/// 按服务商协议（可被第三方中转站自定义协议覆盖）构建对应适配器。
pub fn build_provider(
    info: &ProviderInfo,
    api_key: String,
    base_url_override: Option<&str>,
    timeout: Duration,
) -> Result<Arc<dyn AiProvider>, AiError> {
    build_provider_with_protocol(info, api_key, base_url_override, None, timeout)
}

pub fn build_provider_with_protocol(
    info: &ProviderInfo,
    api_key: String,
    base_url_override: Option<&str>,
    protocol_override: Option<Protocol>,
    timeout: Duration,
) -> Result<Arc<dyn AiProvider>, AiError> {
    let base_url = base_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(info.base_url.as_str());

    match protocol_override.unwrap_or(info.protocol) {
        Protocol::OpenaiCompat => Ok(Arc::new(OpenAiCompatProvider::with_timeout(
            base_url, api_key, timeout,
        )?)),
        Protocol::Anthropic => Ok(Arc::new(AnthropicProvider::with_timeout(
            base_url, api_key, timeout,
        )?)),
        Protocol::Gemini => Ok(Arc::new(GeminiProvider::with_timeout(
            base_url, api_key, timeout,
        )?)),
    }
}

pub(crate) fn build_http_client(timeout: Duration) -> Result<reqwest::Client, AiError> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .user_agent(concat!("JobFinder/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| {
            AiError::new(
                AiErrorKind::Network,
                format!("failed to build http client: {e}"),
            )
        })
}

/// 将 `reqwest::Error` 映射为 `AiError`，剥离 URL 以防止任何敏感参数泄露。
pub(crate) fn map_reqwest_error(err: reqwest::Error) -> AiError {
    if err.is_timeout() {
        AiError::new(AiErrorKind::Timeout, "request timed out")
    } else if err.is_connect() {
        AiError::new(AiErrorKind::Network, "failed to connect to provider")
    } else if err.is_decode() {
        AiError::new(
            AiErrorKind::InvalidResponse,
            "failed to decode provider response",
        )
    } else {
        AiError::new(AiErrorKind::Network, "network transport error")
    }
}
