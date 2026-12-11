//! Anthropic（Claude）协议适配器（SPEC-ai-gateway 第 3.2 节）。

use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

use crate::error::{AiError, AiErrorKind};
use crate::provider::{
    AiProvider, ChatStream, DEFAULT_TIMEOUT, build_http_client, map_reqwest_error,
};
use crate::sse::SseParser;
use crate::types::{ChatChunk, ChatRequest, ChatResponse, ModelOption, Role, Usage};

const ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u32 = 8192;

#[derive(Clone)]
pub struct AnthropicProvider {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl AnthropicProvider {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Result<Self, AiError> {
        Self::with_timeout(base_url, api_key, DEFAULT_TIMEOUT)
    }

    pub fn with_timeout(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, AiError> {
        let client = build_http_client(timeout)?;
        Ok(Self {
            client,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
        })
    }

    fn build_body<'a>(&self, req: &'a ChatRequest, stream: bool) -> AnthropicRequest<'a> {
        let system_parts: Vec<&str> = req
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(|m| m.content.as_str())
            .collect();
        let system = if system_parts.is_empty() {
            None
        } else {
            Some(system_parts.join("\n\n"))
        };

        let messages = req
            .messages
            .iter()
            .filter(|m| m.role != Role::System)
            .map(|m| AnthropicMessage {
                role: match m.role {
                    Role::User => "user",
                    Role::Assistant => "assistant",
                    Role::System => unreachable!(),
                },
                content: &m.content,
            })
            .collect();

        AnthropicRequest {
            model: &req.model,
            max_tokens: req.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
            system,
            messages,
            temperature: req.temperature,
            stream,
        }
    }
}

#[derive(Serialize)]
struct AnthropicRequest<'a> {
    model: &'a str,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    messages: Vec<AnthropicMessage<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    stream: bool,
}

#[derive(Serialize)]
struct AnthropicMessage<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Deserialize)]
struct AnthropicResponse {
    #[serde(default)]
    model: String,
    #[serde(default)]
    content: Vec<AnthropicContentBlock>,
    stop_reason: Option<String>,
    usage: Option<AnthropicUsage>,
}

#[derive(Deserialize)]
struct AnthropicContentBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicUsage {
    #[serde(default)]
    input_tokens: u32,
    #[serde(default)]
    output_tokens: u32,
}

#[derive(Deserialize)]
struct AnthropicModelsResponse {
    #[serde(default)]
    data: Vec<AnthropicModelEntry>,
}

#[derive(Deserialize)]
struct AnthropicModelEntry {
    id: String,
    display_name: Option<String>,
}

#[async_trait]
impl AiProvider for AnthropicProvider {
    async fn chat(&self, req: ChatRequest) -> Result<ChatResponse, AiError> {
        let url = format!("{}/messages", self.base_url);
        let body = self.build_body(&req, false);

        let resp = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = resp.status();
        let text = resp.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(AiError::from_http(status.as_u16(), &text));
        }

        let parsed: AnthropicResponse = serde_json::from_str(&text)
            .map_err(|_| AiError::new(AiErrorKind::InvalidResponse, "invalid anthropic json"))?;

        let truncated = parsed.stop_reason.as_deref() == Some("max_tokens");
        let content: String = parsed
            .content
            .into_iter()
            .filter(|b| b.kind == "text")
            .filter_map(|b| b.text)
            .collect();

        Ok(ChatResponse {
            content,
            model: if parsed.model.is_empty() {
                req.model
            } else {
                parsed.model
            },
            usage: parsed.usage.map(|u| Usage {
                prompt_tokens: u.input_tokens,
                completion_tokens: u.output_tokens,
            }),
            truncated,
        })
    }

    fn chat_stream(&self, req: ChatRequest) -> ChatStream {
        let this = self.clone();
        let stream = futures_util::stream::once(async move {
            let url = format!("{}/messages", this.base_url);
            let body = this.build_body(&req, true);
            let resp = this
                .client
                .post(&url)
                .header("x-api-key", &this.api_key)
                .header("anthropic-version", ANTHROPIC_VERSION)
                .json(&body)
                .send()
                .await
                .map_err(map_reqwest_error)?;

            let status = resp.status();
            if !status.is_success() {
                let text = resp.text().await.map_err(map_reqwest_error)?;
                return Err(AiError::from_http(status.as_u16(), &text));
            }
            Ok(resp.bytes_stream())
        })
        .flat_map(|res| match res {
            Err(e) => futures_util::stream::once(async move { Err(e) }).boxed(),
            Ok(bytes_stream) => {
                let parser = SseParser::new();
                futures_util::stream::unfold(
                    (
                        bytes_stream,
                        parser,
                        std::collections::VecDeque::new(),
                        false,
                    ),
                    |(mut bs, mut parser, mut queue, mut finished)| async move {
                        loop {
                            if let Some(item) = queue.pop_front() {
                                return Some((item, (bs, parser, queue, finished)));
                            }
                            if finished {
                                return None;
                            }
                            match bs.next().await {
                                Some(Ok(bytes)) => {
                                    let text = String::from_utf8_lossy(&bytes);
                                    for ev in parser.push(&text) {
                                        if let Some(chunk) =
                                            parse_anthropic_sse(ev.event.as_deref(), &ev.data)
                                        {
                                            queue.push_back(chunk);
                                        }
                                    }
                                }
                                Some(Err(e)) => {
                                    finished = true;
                                    return Some((
                                        Err(map_reqwest_error(e)),
                                        (bs, parser, queue, finished),
                                    ));
                                }
                                None => {
                                    finished = true;
                                    for ev in parser.finish() {
                                        if let Some(chunk) =
                                            parse_anthropic_sse(ev.event.as_deref(), &ev.data)
                                        {
                                            queue.push_back(chunk);
                                        }
                                    }
                                }
                            }
                        }
                    },
                )
                .boxed()
            }
        });

        Box::pin(stream)
    }

    async fn list_models(&self) -> Result<Vec<ModelOption>, AiError> {
        let url = format!("{}/models", self.base_url);
        let resp = self
            .client
            .get(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = resp.status();
        let text = resp.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(AiError::from_http(status.as_u16(), &text));
        }

        let parsed: AnthropicModelsResponse = serde_json::from_str(&text)
            .map_err(|_| AiError::new(AiErrorKind::InvalidResponse, "invalid models json"))?;

        let mut models: Vec<ModelOption> = parsed
            .data
            .into_iter()
            .map(|m| ModelOption {
                name: m.display_name.unwrap_or_else(|| m.id.clone()),
                id: m.id,
                badges: Vec::new(),
                estimated_cost_hint: None,
                recommended: false,
            })
            .collect();
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }
}

fn parse_anthropic_sse(event: Option<&str>, data: &str) -> Option<Result<ChatChunk, AiError>> {
    let val: serde_json::Value = match serde_json::from_str(data) {
        Ok(v) => v,
        Err(_) => {
            return Some(Err(AiError::new(
                AiErrorKind::InvalidResponse,
                "invalid anthropic sse json",
            )));
        }
    };

    let kind = event.or_else(|| val.get("type").and_then(|v| v.as_str()));
    match kind {
        Some("content_block_delta") => {
            let text = val
                .pointer("/delta/text")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if text.is_empty() {
                None
            } else {
                Some(Ok(ChatChunk {
                    delta: text.to_string(),
                    done: false,
                    usage: None,
                }))
            }
        }
        Some("message_stop") => Some(Ok(ChatChunk {
            delta: String::new(),
            done: true,
            usage: None,
        })),
        Some("error") => Some(Err(AiError::from_http(500, data))),
        _ => None,
    }
}
