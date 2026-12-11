//! 结构化 JSON 输出解析、容错修复与自动重试（ARCHITECTURE 第 6.4 节）。

use serde::de::DeserializeOwned;

use crate::error::{AiError, AiErrorKind};
use crate::provider::AiProvider;
use crate::types::{ChatMessage, ChatRequest};

/// 去除推理模型可能输出的前置 `<think>...</think>` 思考过程。
fn strip_think_blocks(raw: &str) -> &str {
    let mut s = raw.trim().trim_start_matches('\u{feff}').trim();
    loop {
        let lower = s.to_ascii_lowercase();
        if let Some(start) = lower.find("<think>")
            && let Some(rel_end) = lower[start + 7..].find("</think>")
        {
            let after = &s[start + 7 + rel_end + 8..];
            if start == 0 {
                s = after.trim();
                continue;
            }
        }
        break;
    }
    s
}

/// 从 `start`（指向 `{`）起扫描匹配的最外层 `}` 下标（忽略字符串内部的括号）。
fn find_balanced_object_end(s: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (rel_idx, ch) in s[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(start + rel_idx);
                }
            }
            _ => {}
        }
    }
    None
}

/// 从模型输出中提取最外层 JSON 对象（兼容 `<think>`、` ```json ... ``` ` 代码块与前后多余说明）。
pub fn extract_json_block(raw: &str) -> &str {
    let trimmed = strip_think_blocks(raw);

    if let Some(fence_start) = trimmed.find("```") {
        let after_fence = &trimmed[fence_start + 3..];
        let without_lang = after_fence
            .find('\n')
            .map(|i| &after_fence[i + 1..])
            .unwrap_or(after_fence);
        if let Some(end) = without_lang.rfind("```") {
            let candidate = without_lang[..end].trim();
            if candidate.starts_with('{') || candidate.starts_with('[') {
                return candidate;
            }
        }
    }

    if let Some(start) = trimmed.find('{') {
        if let Some(end) = find_balanced_object_end(trimmed, start) {
            return &trimmed[start..=end];
        }
        // 未闭合说明可能被截断：保留从 `{` 到末尾，让 serde_json 明确识别为 EOF 并触发增配 max_tokens 重试
        return &trimmed[start..];
    }

    trimmed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContainerState {
    ObjectExpectKey,
    ObjectExpectColon,
    ObjectExpectValue,
    Array,
}

fn next_non_ws(chars: &[char], from: usize) -> Option<(usize, char)> {
    for (idx, &c) in chars.iter().enumerate().skip(from) {
        if !c.is_whitespace() {
            return Some((idx, c));
        }
    }
    None
}

fn is_valid_json_value_start(ch: char) -> bool {
    matches!(
        ch,
        '"' | '{' | '[' | '-' | '0'..='9' | 't' | 'f' | 'n'
    )
}

/// 修复 LLM 常见 JSON 语法小瑕疵（仅在直接解析失败后启用）：
/// - 字符串内部未转义的英文双引号 `"`（如 `"熟悉"Docker"容器"`）
/// - 字符串内部未转义的控制字符（原始换行 `\n`、`\r`、`\t`）
/// - 对象或数组末尾多余的逗号（trailing comma）
/// - 数组元素之间遗漏的逗号（如 `}{`）
pub fn repair_json(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    let chars: Vec<char> = trimmed.chars().collect();
    let mut out = String::with_capacity(trimmed.len() + 32);
    let mut stack: Vec<ContainerState> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;

    for (i, &ch) in chars.iter().enumerate() {
        if in_string {
            if escaped {
                out.push(ch);
                escaped = false;
                continue;
            }
            match ch {
                '\\' => {
                    out.push(ch);
                    escaped = true;
                }
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    // 跳过非法控制字符
                }
                '"' => {
                    let next = next_non_ws(&chars, i + 1);
                    let is_closing = match (stack.last().copied(), next) {
                        (Some(ContainerState::ObjectExpectKey), Some((_, ':'))) => true,
                        (Some(ContainerState::ObjectExpectKey), _) => false,
                        (Some(ContainerState::ObjectExpectValue), Some((_, '}')))
                        | (Some(ContainerState::ObjectExpectValue), None) => true,
                        (Some(ContainerState::ObjectExpectValue), Some((comma_idx, ','))) => {
                            matches!(
                                next_non_ws(&chars, comma_idx + 1),
                                Some((_, '"' | '}')) | None
                            )
                        }
                        (Some(ContainerState::Array), Some((_, ']')))
                        | (Some(ContainerState::Array), None) => true,
                        (Some(ContainerState::Array), Some((comma_idx, ','))) => {
                            match next_non_ws(&chars, comma_idx + 1) {
                                Some((_, c)) if is_valid_json_value_start(c) || c == ']' => true,
                                None => true,
                                _ => false,
                            }
                        }
                        (_, Some((_, ',' | '}' | ']' | ':'))) | (_, None) => true,
                        _ => false,
                    };

                    if is_closing {
                        out.push('"');
                        in_string = false;
                        if matches!(stack.last(), Some(ContainerState::ObjectExpectKey)) {
                            *stack.last_mut().expect("checked non-empty") =
                                ContainerState::ObjectExpectColon;
                        }
                    } else {
                        out.push_str("\\\"");
                    }
                }
                _ => out.push(ch),
            }
            continue;
        }

        match ch {
            '"' => {
                out.push('"');
                in_string = true;
            }
            '{' => {
                out.push('{');
                stack.push(ContainerState::ObjectExpectKey);
            }
            '[' => {
                out.push('[');
                stack.push(ContainerState::Array);
            }
            '}' => {
                out.push('}');
                if matches!(
                    stack.last(),
                    Some(
                        ContainerState::ObjectExpectKey
                            | ContainerState::ObjectExpectColon
                            | ContainerState::ObjectExpectValue
                    )
                ) {
                    stack.pop();
                }
                if matches!(stack.last(), Some(ContainerState::Array))
                    && let Some((_, next_ch)) = next_non_ws(&chars, i + 1)
                    && matches!(next_ch, '{' | '[' | '"')
                {
                    out.push(',');
                }
            }
            ']' => {
                out.push(']');
                if matches!(stack.last(), Some(ContainerState::Array)) {
                    stack.pop();
                }
                if matches!(stack.last(), Some(ContainerState::Array))
                    && let Some((_, next_ch)) = next_non_ws(&chars, i + 1)
                    && matches!(next_ch, '{' | '[' | '"')
                {
                    out.push(',');
                }
            }
            ':' => {
                out.push(':');
                if matches!(stack.last(), Some(ContainerState::ObjectExpectColon)) {
                    *stack.last_mut().expect("checked non-empty") =
                        ContainerState::ObjectExpectValue;
                }
            }
            ',' => {
                if let Some((_, next_ch)) = next_non_ws(&chars, i + 1)
                    && matches!(next_ch, '}' | ']')
                {
                    // 去除尾随逗号
                    continue;
                }
                out.push(',');
                if matches!(stack.last(), Some(ContainerState::ObjectExpectValue)) {
                    *stack.last_mut().expect("checked non-empty") =
                        ContainerState::ObjectExpectKey;
                }
            }
            _ => out.push(ch),
        }
    }

    out
}

/// 先尝试直接反序列化，失败后再用 `repair_json` 做容错修复后重试反序列化。
pub fn parse_json_tolerant<T: DeserializeOwned>(raw: &str) -> Result<T, serde_json::Error> {
    let extracted = extract_json_block(raw);
    match serde_json::from_str::<T>(extracted) {
        Ok(parsed) => Ok(parsed),
        Err(direct_err) => {
            let repaired = repair_json(extracted);
            if repaired != extracted
                && let Ok(parsed) = serde_json::from_str::<T>(&repaired)
            {
                return Ok(parsed);
            }
            Err(direct_err)
        }
    }
}

fn error_snippet(raw: &str, err: &serde_json::Error) -> Option<String> {
    let line_idx = err.line().checked_sub(1)?;
    let line = raw.lines().nth(line_idx)?;
    let col = err.column().saturating_sub(1);
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let center = col.min(chars.len());
    let start = center.saturating_sub(60);
    let end = (center + 60).min(chars.len());
    let snippet: String = chars[start..end].iter().collect();
    Some(snippet)
}

/// 尝试将因 max_tokens 截断而未闭合的 JSON 补全为可解析的合法 JSON（仅作为重试仍截断时的兜底）。
fn close_truncated_json(raw: &str) -> Option<String> {
    let repaired = repair_json(raw);
    if !repaired.starts_with('{') && !repaired.starts_with('[') {
        return None;
    }

    // 尝试若干候选截断点：先尝试直接补全闭合当前字符串与括号，
    // 若因半截 key（如 `{"a":1,"incomp`）导致语法不合法，则逐步回退到上一个顶层/嵌套逗号处丢弃残缺尾部。
    let mut candidate_prefix = repaired.as_str();
    for _ in 0..8 {
        if let Some(closed) = close_prefix(candidate_prefix)
            && serde_json::from_str::<serde_json::Value>(&closed).is_ok()
        {
            return Some(closed);
        }
        // 回退到最后一个位于字符串之外的逗号
        match last_comma_outside_string(candidate_prefix) {
            Some(comma_idx) if comma_idx > 0 => {
                candidate_prefix = &candidate_prefix[..comma_idx];
            }
            _ => break,
        }
    }
    None
}

fn close_prefix(prefix: &str) -> Option<String> {
    let mut out = String::with_capacity(prefix.len() + 16);
    let mut stack: Vec<char> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;

    for ch in prefix.chars() {
        out.push(ch);
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => stack.push('}'),
            '[' => stack.push(']'),
            '}' | ']' if stack.last() == Some(&ch) => {
                stack.pop();
            }
            _ => {}
        }
    }

    if in_string {
        if escaped {
            out.pop();
        }
        out.push('"');
    }

    let trimmed = out.trim_end();
    let trimmed = trimmed.trim_end_matches(',').trim_end();
    let mut final_str = trimmed.to_string();
    while let Some(closing) = stack.pop() {
        final_str.push(closing);
    }

    if final_str.is_empty() {
        None
    } else {
        Some(final_str)
    }
}

fn last_comma_outside_string(s: &str) -> Option<usize> {
    let mut in_string = false;
    let mut escaped = false;
    let mut last_comma = None;

    for (idx, ch) in s.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            ',' => last_comma = Some(idx),
            _ => {}
        }
    }
    last_comma
}

/// 调用 AI 并将返回内容反序列化为 `T`；若首次 JSON 解析失败，先尝试本地容错修复，
/// 仍失败则附带错误信息（或针对截断放开 max_tokens）自动重试一次。
pub async fn chat_json<T: DeserializeOwned>(
    provider: &dyn AiProvider,
    mut req: ChatRequest,
) -> Result<(T, String), AiError> {
    req.json_mode = true;
    let first = provider.chat(req.clone()).await?;

    match parse_json_tolerant::<T>(&first.content) {
        Ok(parsed) => Ok((parsed, first.model)),
        Err(first_err) => {
            if first.truncated || first_err.is_eof() {
                // 放开人为 max_tokens 限制（兼容推理/思考模型，避免 thinking 占满额度截断 JSON）
                req.max_tokens = None;
                req.messages.push(ChatMessage::user(
                    "你上一次的 JSON 输出因过长被截断，导致无法完整解析。请显著精简每条描述的字数并控制数组条目数量，重新输出一个完整、严格合法的 JSON 对象，不要包含任何解释或 Markdown 文本，字符串内部如需引号请使用中文引号「」或正确转义。",
                ));
            } else {
                let extracted = extract_json_block(&first.content);
                if first.content.chars().count() <= 1500 {
                    req.messages.push(ChatMessage::assistant(first.content));
                    req.messages.push(ChatMessage::user(format!(
                        "你的输出无法解析为合法 JSON（错误：{first_err}）。请严格只输出合法的 JSON 对象，不要包含任何解释或 Markdown 文本；字符串内部避免未转义的英文双引号 \"。"
                    )));
                } else {
                    let snippet_hint = error_snippet(extracted, &first_err)
                        .map(|s| format!("出错片段附近：{s}。"))
                        .unwrap_or_default();
                    req.messages.push(ChatMessage::user(format!(
                        "你上一次的 JSON 输出格式有误（错误：{first_err}）。{snippet_hint}请重新输出精简且严格合法的 JSON 对象，不要包含任何解释或 Markdown 文本，字符串内部如需引号请使用中文引号「」或正确转义 \\\"。"
                    )));
                }
            }

            let retry = provider.chat(req).await?;
            match parse_json_tolerant::<T>(&retry.content) {
                Ok(parsed) => Ok((parsed, retry.model)),
                Err(e) => {
                    if (retry.truncated || e.is_eof())
                        && let Some(closed) = close_truncated_json(extract_json_block(&retry.content))
                        && let Ok(parsed) = serde_json::from_str::<T>(&closed)
                    {
                        return Ok((parsed, retry.model));
                    }
                    Err(AiError::new(
                        AiErrorKind::InvalidResponse,
                        format!("structured json parse failed after retry: {e}"),
                    ))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use serde::Deserialize;

    use super::*;
    use crate::provider::ChatStream;
    use crate::types::{ChatResponse, ModelOption};

    #[derive(Debug, Deserialize, PartialEq, Eq)]
    struct SampleInsight {
        score: u8,
        summary: String,
        #[serde(default)]
        suggestions: Vec<String>,
    }

    struct MockProvider {
        responses: Mutex<Vec<ChatResponse>>,
        seen_requests: Arc<Mutex<Vec<ChatRequest>>>,
    }

    #[async_trait]
    impl AiProvider for MockProvider {
        async fn chat(&self, req: ChatRequest) -> Result<ChatResponse, AiError> {
            self.seen_requests.lock().unwrap().push(req);
            Ok(self.responses.lock().unwrap().remove(0))
        }

        fn chat_stream(&self, _req: ChatRequest) -> ChatStream {
            unimplemented!()
        }

        async fn list_models(&self) -> Result<Vec<ModelOption>, AiError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn extracts_json_from_fenced_and_prose_responses() {
        let fenced = "```json\n{\"score\": 90}\n```";
        assert_eq!(extract_json_block(fenced), "{\"score\": 90}");

        let prose = "以下是分析结果：\n{\"score\": 85}\n希望对你有帮助。";
        assert_eq!(extract_json_block(prose), "{\"score\": 85}");

        let prose_with_fence = "以下是分析结果：\n```json\n{\"score\": 88}\n```\n祝好！";
        assert_eq!(extract_json_block(prose_with_fence), "{\"score\": 88}");

        let with_think = "<think>\n分析 {内部草稿}...\n</think>\n{\"score\": 91}\n附注：{额外说明}";
        assert_eq!(extract_json_block(with_think), "{\"score\": 91}");
    }

    #[test]
    fn repairs_unescaped_quotes_inside_array_and_object_strings() {
        // 复现典型报错：expected `,` or `]` at line 1 column ...
        let broken = r#"{"score": 82, "summary": "候选人熟悉"高并发"架构", "suggestions": ["在简历中突出"微服务"项目经验", "补充"K8s", 以及"云原生"案例",]}"#;
        assert!(serde_json::from_str::<SampleInsight>(broken).is_err());

        let parsed: SampleInsight = parse_json_tolerant(broken).expect("should repair and parse");
        assert_eq!(parsed.score, 82);
        assert_eq!(parsed.summary, r#"候选人熟悉"高并发"架构"#);
        assert_eq!(
            parsed.suggestions,
            vec![
                r#"在简历中突出"微服务"项目经验"#,
                r#"补充"K8s", 以及"云原生"案例"#,
            ]
        );
    }

    #[test]
    fn repairs_raw_newlines_and_missing_comma_between_objects() {
        #[derive(Debug, Deserialize, PartialEq, Eq)]
        struct Item {
            name: String,
        }
        #[derive(Debug, Deserialize, PartialEq, Eq)]
        struct Wrapper {
            items: Vec<Item>,
        }

        let broken = "{\"items\": [{\"name\": \"第一行\n第二行\"} {\"name\": \"第二项\",}]}";
        let parsed: Wrapper = parse_json_tolerant(broken).expect("should repair");
        assert_eq!(parsed.items.len(), 2);
        assert_eq!(parsed.items[0].name, "第一行\n第二行");
        assert_eq!(parsed.items[1].name, "第二项");
    }

    #[tokio::test]
    async fn retries_with_bumped_max_tokens_when_truncated() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let provider = MockProvider {
            responses: Mutex::new(vec![
                ChatResponse {
                    content: r#"{"score": 80, "summary": "被截断"#.to_string(),
                    model: "mock-model".to_string(),
                    usage: None,
                    truncated: true,
                },
                ChatResponse {
                    content: r#"{"score": 80, "summary": "完整结果", "suggestions": ["建议1"]}"#
                        .to_string(),
                    model: "mock-model".to_string(),
                    usage: None,
                    truncated: false,
                },
            ]),
            seen_requests: Arc::clone(&seen),
        };

        let req = ChatRequest {
            model: "mock-model".to_string(),
            messages: vec![ChatMessage::user("analyze")],
            max_tokens: Some(3072),
            temperature: Some(0.2),
            json_mode: true,
        };

        let (parsed, model) = chat_json::<SampleInsight>(&provider, req)
            .await
            .expect("retry should succeed");
        assert_eq!(model, "mock-model");
        assert_eq!(parsed.summary, "完整结果");

        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].max_tokens, None);
        // 截断重试不应把半截 assistant 内容再塞回对话
        assert_eq!(requests[1].messages.len(), 2);
    }

    #[tokio::test]
    async fn recovers_truncated_json_on_retry_eof_fallback() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let provider = MockProvider {
            responses: Mutex::new(vec![
                ChatResponse {
                    content: r#"{"score": 82, "summary": "第一次被截断"#.to_string(),
                    model: "mock-model".to_string(),
                    usage: None,
                    truncated: true,
                },
                ChatResponse {
                    content: r#"{"score": 82, "summary": "整体不错", "suggestions": ["补充量化数据", "突出架构"#.to_string(),
                    model: "mock-model".to_string(),
                    usage: None,
                    truncated: true,
                },
            ]),
            seen_requests: Arc::clone(&seen),
        };

        let req = ChatRequest {
            model: "mock-model".to_string(),
            messages: vec![ChatMessage::user("analyze")],
            max_tokens: None,
            temperature: Some(0.2),
            json_mode: true,
        };

        let (parsed, _) = chat_json::<SampleInsight>(&provider, req)
            .await
            .expect("should recover truncated JSON after retry");
        assert_eq!(parsed.score, 82);
        assert_eq!(parsed.summary, "整体不错");
        assert!(!parsed.suggestions.is_empty());
    }
}
