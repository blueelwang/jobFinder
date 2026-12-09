use futures_util::StreamExt;
use jf_ai::{
    AiErrorKind, AiProvider, AnthropicProvider, ChatMessage, ChatRequest, DEFAULT_TIMEOUT,
    GeminiProvider, Registry, build_provider,
};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ANTHROPIC_KEY: &str = "sk-ant-secret-test-key-4321";
const GEMINI_KEY: &str = "AIzaSecretTestKey5678";

#[tokio::test]
async fn anthropic_chat_stream_and_models() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/messages"))
        .and(header("x-api-key", ANTHROPIC_KEY))
        .and(header("anthropic-version", "2023-06-01"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "claude-sonnet-4-20250514",
            "content": [{ "type": "text", "text": "Hello Claude" }],
            "usage": { "input_tokens": 10, "output_tokens": 3 }
        })))
        .mount(&server)
        .await;

    let provider = AnthropicProvider::new(server.uri(), ANTHROPIC_KEY).unwrap();
    let mut req = ChatRequest::simple("claude-sonnet-4-20250514", "hi");
    req.messages.insert(0, ChatMessage::system("be concise"));

    let resp = provider.chat(req).await.unwrap();
    assert_eq!(resp.content, "Hello Claude");
    assert_eq!(resp.usage.unwrap().completion_tokens, 3);

    // Models
    Mock::given(method("GET"))
        .and(path("/models"))
        .and(header("x-api-key", ANTHROPIC_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [{ "id": "claude-sonnet-4-20250514", "display_name": "Claude Sonnet 4" }]
        })))
        .mount(&server)
        .await;

    let models = provider.list_models().await.unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].name, "Claude Sonnet 4");
}

#[tokio::test]
async fn anthropic_stream_and_balance_error() {
    let server = MockServer::start().await;
    let sse = concat!(
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"A\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"B\"}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n"
    );

    Mock::given(method("POST"))
        .and(path("/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse))
        .mount(&server)
        .await;

    let provider = AnthropicProvider::new(server.uri(), ANTHROPIC_KEY).unwrap();
    let mut stream = provider.chat_stream(ChatRequest::simple("claude-sonnet-4-20250514", "hi"));
    let mut out = String::new();
    let mut done = false;
    while let Some(item) = stream.next().await {
        let c = item.unwrap();
        out.push_str(&c.delta);
        done |= c.done;
    }
    assert_eq!(out, "AB");
    assert!(done);

    // 余额不足识别 + 不泄露 Key
    let err_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/messages"))
        .respond_with(ResponseTemplate::new(400).set_body_string(
            r#"{"error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API."}}"#,
        ))
        .mount(&err_server)
        .await;

    let err_provider = AnthropicProvider::new(err_server.uri(), ANTHROPIC_KEY).unwrap();
    let err = err_provider
        .chat(ChatRequest::simple("claude-sonnet-4-20250514", "hi"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, AiErrorKind::InsufficientBalance);
    assert!(!err.to_string().contains(ANTHROPIC_KEY));
}

#[tokio::test]
async fn gemini_uses_header_key_and_supports_chat_stream_models_and_safety() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/models/gemini-2.5-flash:generateContent"))
        .and(header("x-goog-api-key", GEMINI_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "candidates": [{
                "content": { "parts": [{ "text": "Hello Gemini" }] },
                "finishReason": "STOP"
            }],
            "usageMetadata": { "promptTokenCount": 5, "candidatesTokenCount": 2 }
        })))
        .mount(&server)
        .await;

    let provider = GeminiProvider::new(server.uri(), GEMINI_KEY).unwrap();
    let resp = provider
        .chat(ChatRequest::simple("gemini-2.5-flash", "hi"))
        .await
        .unwrap();
    assert_eq!(resp.content, "Hello Gemini");
    assert_eq!(resp.usage.unwrap().prompt_tokens, 5);

    // Stream
    let sse = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"流式\"}]}}]}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"回复\"}]},\"finishReason\":\"STOP\"}]}\n\n"
    );
    Mock::given(method("POST"))
        .and(path("/models/gemini-2.5-flash:streamGenerateContent"))
        .and(query_param("alt", "sse"))
        .and(header("x-goog-api-key", GEMINI_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse))
        .mount(&server)
        .await;

    let mut stream = provider.chat_stream(ChatRequest::simple("gemini-2.5-flash", "hi"));
    let mut text = String::new();
    let mut done = false;
    while let Some(item) = stream.next().await {
        let c = item.unwrap();
        text.push_str(&c.delta);
        done |= c.done;
    }
    assert_eq!(text, "流式回复");
    assert!(done);

    // Models（只保留 generateContent 且去掉 models/ 前缀）
    Mock::given(method("GET"))
        .and(path("/models"))
        .and(header("x-goog-api-key", GEMINI_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "models": [
                {
                    "name": "models/gemini-2.5-flash",
                    "displayName": "Gemini 2.5 Flash",
                    "supportedGenerationMethods": ["generateContent"]
                },
                {
                    "name": "models/embedding-001",
                    "displayName": "Embedding",
                    "supportedGenerationMethods": ["embedContent"]
                }
            ]
        })))
        .mount(&server)
        .await;

    let models = provider.list_models().await.unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "gemini-2.5-flash");

    // Safety block
    let safety_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/models/gemini-2.5-flash:generateContent"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "candidates": [{ "finishReason": "SAFETY" }]
        })))
        .mount(&safety_server)
        .await;

    let sp = GeminiProvider::new(safety_server.uri(), GEMINI_KEY).unwrap();
    let err = sp
        .chat(ChatRequest::simple("gemini-2.5-flash", "blocked"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, AiErrorKind::ContentFiltered);
    assert!(!err.to_string().contains(GEMINI_KEY));
}

#[test]
fn factory_builds_all_builtin_providers() {
    let reg = Registry::builtin().unwrap();
    for info in reg.all() {
        assert!(
            build_provider(info, "sk-test-key-1234567890".into(), None, DEFAULT_TIMEOUT).is_ok(),
            "failed to build provider {}",
            info.id
        );
    }
}
