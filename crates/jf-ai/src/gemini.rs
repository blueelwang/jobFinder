//! Google Gemini 协议适配器（SPEC-ai-gateway 第 3.2 节）。
//!
//! API Key 统一放入 `x-goog-api-key` 请求头，绝不拼接在 URL 查询参数中。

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
pub struct GeminiProvider {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl GeminiProvider {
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

    fn build_body<'a>(&self, req: &'a ChatRequest) -> GeminiRequest<'a> {
        let system_parts: Vec<GeminiPart<'a>> = req
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(|m| GeminiPart { text: &m.content })
            .collect();

        let system_instruction = if system_parts.is_empty() {
            None
        } else {
            Some(GeminiContent {
                role: None,
                parts: system_parts,
            })
        };

        let contents = req
            .messages
            .iter()
            .filter(|m| m.role != Role::System)
            .map(|m| GeminiContent {
                role: Some(match m.role {
                    Role::User => "user",
                    Role::Assistant => "model",
                    Role::System => unreachable!(),
                }),
                parts: vec![GeminiPart { text: &m.content }],
            })
            .collect();

        let generation_config =
            if req.max_tokens.is_some() || req.temperature.is_some() || req.json_mode {
                Some(GeminiGenerationConfig {
                    max_output_tokens: req.max_tokens,
                    temperature: req.temperature,
                    response_mime_type: if req.json_mode {
                        Some("application/json")
                    } else {
                        None
                    },
                })
            } else {
                None
            };

        GeminiRequest {
            system_instruction,
            contents,
            generation_config,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    system_instruction: Option<GeminiContent<'a>>,
    contents: Vec<GeminiContent<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation_config: Option<GeminiGenerationConfig>,
}

#[derive(Serialize)]
struct GeminiContent<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    parts: Vec<GeminiPart<'a>>,
}

#[derive(Serialize)]
struct GeminiPart<'a> {
    text: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiGenerationConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_mime_type: Option<&'static str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiResponse {
    #[serde(default)]
    candidates: Vec<GeminiCandidate>,
    prompt_feedback: Option<GeminiPromptFeedback>,
    usage_metadata: Option<GeminiUsage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiPromptFeedback {
    block_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiCandidate {
    content: Option<GeminiRespContent>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct GeminiRespContent {
    #[serde(default)]
    parts: Vec<GeminiRespPart>,
}

#[derive(Deserialize)]
struct GeminiRespPart {
    text: Option<String>,
    #[serde(default)]
    thought: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiUsage {
    #[serde(default)]
    prompt_token_count: u32,
    #[serde(default)]
    candidates_token_count: u32,
}

#[derive(Deserialize)]
struct GeminiModelsResponse {
    #[serde(default)]
    models: Vec<GeminiModelEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiModelEntry {
    name: String,
    display_name: Option<String>,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

#[async_trait]
impl AiProvider for GeminiProvider {
    async fn chat(&self, req: ChatRequest) -> Result<ChatResponse, AiError> {
        let model_id = req.model.strip_prefix("models/").unwrap_or(&req.model);
        let url = format!("{}/models/{model_id}:generateContent", self.base_url);
        let body = self.build_body(&req);

        let resp = self
            .client
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = resp.status();
        let text = resp.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(AiError::from_http(status.as_u16(), &text));
        }

        let parsed: GeminiResponse = serde_json::from_str(&text)
            .map_err(|_| AiError::new(AiErrorKind::InvalidResponse, "invalid gemini json"))?;

        if parsed
            .prompt_feedback
            .as_ref()
            .and_then(|f| f.block_reason.as_deref())
            .is_some()
        {
            return Err(AiError::new(
                AiErrorKind::ContentFiltered,
                "prompt blocked by gemini safety",
            ));
        }

        let candidate = parsed
            .candidates
            .into_iter()
            .next()
            .ok_or_else(|| AiError::new(AiErrorKind::InvalidResponse, "empty candidates"))?;

        if candidate.finish_reason.as_deref() == Some("SAFETY") {
            return Err(AiError::new(
                AiErrorKind::ContentFiltered,
                "response blocked by gemini safety",
            ));
        }

        let truncated = candidate.finish_reason.as_deref() == Some("MAX_TOKENS");
        let content: String = candidate
            .content
            .map(|c| {
                c.parts
                    .into_iter()
                    .filter(|p| !p.thought)
                    .filter_map(|p| p.text)
                    .collect()
            })
            .unwrap_or_default();

        Ok(ChatResponse {
            content,
            model: model_id.to_string(),
            usage: parsed.usage_metadata.map(|u| Usage {
                prompt_tokens: u.prompt_token_count,
                completion_tokens: u.candidates_token_count,
            }),
            truncated,
        })
    }

    fn chat_stream(&self, req: ChatRequest) -> ChatStream {
        let this = self.clone();
        let stream = futures_util::stream::once(async move {
            let model_id = req.model.strip_prefix("models/").unwrap_or(&req.model);
            let url = format!(
                "{}/models/{model_id}:streamGenerateContent?alt=sse",
                this.base_url
            );
            let body = this.build_body(&req);
            let resp = this
                .client
                .post(&url)
                .header("x-goog-api-key", &this.api_key)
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
                                        if let Some(chunk) = parse_gemini_sse(&ev.data) {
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
                                        if let Some(chunk) = parse_gemini_sse(&ev.data) {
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
            .header("x-goog-api-key", &self.api_key)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = resp.status();
        let text = resp.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(AiError::from_http(status.as_u16(), &text));
        }

        let parsed: GeminiModelsResponse = serde_json::from_str(&text)
            .map_err(|_| AiError::new(AiErrorKind::InvalidResponse, "invalid models json"))?;

        let mut models: Vec<ModelOption> = parsed
            .models
            .into_iter()
            .filter(|m| {
                m.supported_generation_methods.is_empty()
                    || m.supported_generation_methods
                        .iter()
                        .any(|method| method == "generateContent")
            })
            .map(|m| {
                let id = m
                    .name
                    .strip_prefix("models/")
                    .unwrap_or(&m.name)
                    .to_string();
                let name = m.display_name.unwrap_or_else(|| id.clone());
                ModelOption {
                    id,
                    name,
                    badges: Vec::new(),
                    estimated_cost_hint: None,
                    recommended: false,
                }
            })
            .collect();
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }
}

fn parse_gemini_sse(data: &str) -> Option<Result<ChatChunk, AiError>> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed: GeminiResponse = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(_) => {
            return Some(Err(AiError::new(
                AiErrorKind::InvalidResponse,
                "invalid gemini sse json",
            )));
        }
    };

    let usage = parsed.usage_metadata.map(|u| Usage {
        prompt_tokens: u.prompt_token_count,
        completion_tokens: u.candidates_token_count,
    });

    if let Some(candidate) = parsed.candidates.into_iter().next() {
        if candidate.finish_reason.as_deref() == Some("SAFETY") {
            return Some(Err(AiError::new(
                AiErrorKind::ContentFiltered,
                "stream blocked by gemini safety",
            )));
        }
        let delta: String = candidate
            .content
            .map(|c| {
                c.parts
                    .into_iter()
                    .filter(|p| !p.thought)
                    .filter_map(|p| p.text)
                    .collect()
            })
            .unwrap_or_default();
        let done = candidate.finish_reason.is_some();
        if !delta.is_empty() || done || usage.is_some() {
            return Some(Ok(ChatChunk { delta, done, usage }));
        }
    }
    None
}
