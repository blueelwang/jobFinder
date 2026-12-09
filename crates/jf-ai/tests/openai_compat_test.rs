use std::time::Duration;

use futures_util::StreamExt;
use jf_ai::{AiErrorKind, AiProvider, ChatRequest, OpenAiCompatProvider};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TEST_SECRET_KEY: &str = "sk-super-secret-test-key-9999";

#[tokio::test]
async fn chat_and_test_connection_succeed() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .and(header("authorization", format!("Bearer {TEST_SECRET_KEY}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "model": "deepseek-chat",
            "choices": [{
                "message": { "role": "assistant", "content": "OK" },
                "finish_reason": "stop"
            }],
            "usage": { "prompt_tokens": 8, "completion_tokens": 2 }
        })))
        .mount(&server)
        .await;

    let provider = OpenAiCompatProvider::new(server.uri(), TEST_SECRET_KEY).unwrap();
    let resp = provider
        .chat(ChatRequest::simple("deepseek-chat", "hello"))
        .await
        .unwrap();
    assert_eq!(resp.content, "OK");
    assert_eq!(resp.model, "deepseek-chat");
    assert_eq!(resp.usage.unwrap().prompt_tokens, 8);

    let test_res = provider.test_connection("deepseek-chat").await.unwrap();
    assert_eq!(test_res.model, "deepseek-chat");
}

#[tokio::test]
async fn chat_stream_yields_deltas_and_done() {
    let server = MockServer::start().await;
    let sse_body = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"，世界\"}}]}\n\n",
        "data: [DONE]\n\n"
    );

    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(sse_body),
        )
        .mount(&server)
        .await;

    let provider = OpenAiCompatProvider::new(server.uri(), TEST_SECRET_KEY).unwrap();
    let mut stream = provider.chat_stream(ChatRequest::simple("deepseek-chat", "hi"));
    let mut combined = String::new();
    let mut saw_done = false;
    while let Some(item) = stream.next().await {
        let chunk = item.unwrap();
        combined.push_str(&chunk.delta);
        if chunk.done {
            saw_done = true;
        }
    }
    assert_eq!(combined, "你好，世界");
    assert!(saw_done);
}

#[tokio::test]
async fn list_models_parses_and_sorts() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/models"))
        .and(header("authorization", format!("Bearer {TEST_SECRET_KEY}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [
                { "id": "deepseek-reasoner" },
                { "id": "deepseek-chat" }
            ]
        })))
        .mount(&server)
        .await;

    let provider = OpenAiCompatProvider::new(server.uri(), TEST_SECRET_KEY).unwrap();
    let models = provider.list_models().await.unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "deepseek-chat");
    assert_eq!(models[1].id, "deepseek-reasoner");
}

#[tokio::test]
async fn maps_http_errors_and_never_leaks_api_key() {
    let cases = [
        (
            401,
            r#"{"error":{"message":"Invalid API key"}}"#,
            AiErrorKind::Auth,
        ),
        (
            402,
            r#"{"error":{"message":"Insufficient Balance"}}"#,
            AiErrorKind::InsufficientBalance,
        ),
        (
            404,
            r#"{"error":{"message":"Model not found"}}"#,
            AiErrorKind::ModelNotFound,
        ),
        (
            429,
            r#"{"error":{"message":"Rate limit reached"}}"#,
            AiErrorKind::RateLimited,
        ),
        (
            500,
            r#"{"error":{"message":"Internal error"}}"#,
            AiErrorKind::ServerError,
        ),
    ];

    for (status, body, expected_kind) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(status).set_body_string(body))
            .mount(&server)
            .await;

        let provider = OpenAiCompatProvider::new(server.uri(), TEST_SECRET_KEY).unwrap();
        let err = provider
            .chat(ChatRequest::simple("deepseek-chat", "hi"))
            .await
            .unwrap_err();
        assert_eq!(err.kind, expected_kind, "status {status}");
        assert!(!err.to_string().contains(TEST_SECRET_KEY));
        assert!(!format!("{err:?}").contains(TEST_SECRET_KEY));
    }
}

#[tokio::test]
async fn maps_timeout_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(300)))
        .mount(&server)
        .await;

    let provider = OpenAiCompatProvider::with_timeout(
        server.uri(),
        TEST_SECRET_KEY,
        Duration::from_millis(50),
    )
    .unwrap();
    let err = provider
        .chat(ChatRequest::simple("deepseek-chat", "hi"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, AiErrorKind::Timeout);
}
