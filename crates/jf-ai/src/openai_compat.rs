//! OpenAI 兼容协议适配器：覆盖 DeepSeek、通义千问、Kimi、智谱、豆包、OpenAI、xAI 等。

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

#[derive(Clone)]
pub struct OpenAiCompatProvider {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl OpenAiCompatProvider {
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

    fn build_body<'a>(&self, req: &'a ChatRequest, stream: bool) -> OpenAiChatBody<'a> {
        let messages = req
            .messages
            .iter()
            .map(|m| OpenAiMessage {
                role: match m.role {
                    Role::System => "system",
                    Role::User => "user",
                    Role::Assistant => "assistant",
                },
                content: &m.content,
            })
            .collect();

        OpenAiChatBody {
            model: &req.model,
            messages,
            max_tokens: req.max_tokens,
            temperature: req.temperature,
            stream,
            response_format: if req.json_mode {
                Some(ResponseFormat {
                    kind: "json_object",
                })
            } else {
                None
            },
        }
    }
}

#[derive(Serialize)]
struct OpenAiChatBody<'a> {
    model: &'a str,
    messages: Vec<OpenAiMessage<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<ResponseFormat>,
}

#[derive(Serialize)]
struct OpenAiMessage<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Deserialize)]
struct OpenAiChatResponse {
    #[serde(default)]
    model: String,
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
    usage: Option<OpenAiUsage>,
}

#[derive(Deserialize)]
struct OpenAiChoice {
    message: Option<OpenAiChoiceMessage>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiChoiceMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiUsage {
    prompt_tokens: u32,
    completion_tokens: u32,
}

#[derive(Deserialize)]
struct OpenAiStreamChunk {
    #[serde(default)]
    choices: Vec<OpenAiStreamChoice>,
    usage: Option<OpenAiUsage>,
}

#[derive(Deserialize)]
struct OpenAiStreamChoice {
    delta: Option<OpenAiStreamDelta>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiStreamDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiModelsResponse {
    #[serde(default)]
    data: Vec<OpenAiModelEntry>,
}

#[derive(Deserialize)]
struct OpenAiModelEntry {
    id: String,
}

#[async_trait]
impl AiProvider for OpenAiCompatProvider {
    async fn chat(&self, req: ChatRequest) -> Result<ChatResponse, AiError> {
        let url = format!("{}/chat/completions", self.base_url);
        let body = self.build_body(&req, false);

        let resp = self
            .client
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = resp.status();
        let text = resp.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(AiError::from_http(status.as_u16(), &text));
        }

        let parsed: OpenAiChatResponse = serde_json::from_str(&text)
            .map_err(|_| AiError::new(AiErrorKind::InvalidResponse, "invalid chat json"))?;

        let choice = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| AiError::new(AiErrorKind::InvalidResponse, "empty choices"))?;

        if choice.finish_reason.as_deref() == Some("content_filter") {
            return Err(AiError::new(
                AiErrorKind::ContentFiltered,
                "response blocked by content filter",
            ));
        }

        let truncated = choice.finish_reason.as_deref() == Some("length");
        let content = choice.message.and_then(|m| m.content).unwrap_or_default();

        Ok(ChatResponse {
            content,
            model: if parsed.model.is_empty() {
                req.model
            } else {
                parsed.model
            },
            usage: parsed.usage.map(|u| Usage {
                prompt_tokens: u.prompt_tokens,
                completion_tokens: u.completion_tokens,
            }),
            truncated,
        })
    }

    fn chat_stream(&self, req: ChatRequest) -> ChatStream {
        let this = self.clone();
        let stream = futures_util::stream::once(async move {
            let url = format!("{}/chat/completions", this.base_url);
            let body = this.build_body(&req, true);
            let resp = this
                .client
                .post(&url)
                .bearer_auth(&this.api_key)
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
                                        if let Some(chunk) = parse_openai_sse(&ev.data) {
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
                                        if let Some(chunk) = parse_openai_sse(&ev.data) {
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
            .bearer_auth(&self.api_key)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = resp.status();
        let text = resp.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(AiError::from_http(status.as_u16(), &text));
        }

        let parsed: OpenAiModelsResponse = serde_json::from_str(&text)
            .map_err(|_| AiError::new(AiErrorKind::InvalidResponse, "invalid models json"))?;

        let mut models: Vec<ModelOption> = parsed
            .data
            .into_iter()
            .map(|m| ModelOption {
                name: m.id.clone(),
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

fn parse_openai_sse(data: &str) -> Option<Result<ChatChunk, AiError>> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "[DONE]" {
        return Some(Ok(ChatChunk {
            delta: String::new(),
            done: true,
            usage: None,
        }));
    }

    let parsed: OpenAiStreamChunk = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(_) => {
            return Some(Err(AiError::new(
                AiErrorKind::InvalidResponse,
                "invalid sse chunk json",
            )));
        }
    };

    let usage = parsed.usage.map(|u| Usage {
        prompt_tokens: u.prompt_tokens,
        completion_tokens: u.completion_tokens,
    });

    if let Some(choice) = parsed.choices.into_iter().next() {
        if choice.finish_reason.as_deref() == Some("content_filter") {
            return Some(Err(AiError::new(
                AiErrorKind::ContentFiltered,
                "stream blocked by content filter",
            )));
        }
        let delta = choice.delta.and_then(|d| d.content).unwrap_or_default();
        let done = choice.finish_reason.is_some();
        if !delta.is_empty() || done || usage.is_some() {
            return Some(Ok(ChatChunk { delta, done, usage }));
        }
    } else if usage.is_some() {
        return Some(Ok(ChatChunk {
            delta: String::new(),
            done: false,
            usage,
        }));
    }

    None
}
