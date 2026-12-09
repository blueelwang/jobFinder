//! JobFinder AI 网关（PRD 4.1，SPEC-ai-gateway）。

pub mod anthropic;
pub mod error;
pub mod gemini;
pub mod openai_compat;
pub mod prompts;
pub mod provider;
pub mod registry;
pub mod sse;
pub mod structured;
pub mod types;

pub use anthropic::AnthropicProvider;
pub use error::{AiError, AiErrorKind};
pub use gemini::GeminiProvider;
pub use openai_compat::OpenAiCompatProvider;
pub use provider::{
    AiProvider, ChatStream, DEFAULT_TIMEOUT, TEST_CONNECTION_TIMEOUT, build_provider,
    build_provider_with_protocol,
};
pub use registry::{Group, Priority, Protocol, ProviderInfo, Registry};
pub use structured::{chat_json, extract_json_block};
pub use types::{
    ChatChunk, ChatMessage, ChatRequest, ChatResponse, ModelOption, Role, TestResult, Usage,
};
