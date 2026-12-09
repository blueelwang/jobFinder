//! 结构化 JSON 输出解析与自动修复重试（ARCHITECTURE 第 6.4 节）。

use serde::de::DeserializeOwned;

use crate::error::{AiError, AiErrorKind};
use crate::provider::AiProvider;
use crate::types::{ChatMessage, ChatRequest};

/// 从模型输出中提取最外层 JSON 对象（兼容 ```json ... ``` 代码块与前后多余说明）。
pub fn extract_json_block(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(after_fence) = trimmed.strip_prefix("```") {
        let without_lang = after_fence
            .find('\n')
            .map(|i| &after_fence[i + 1..])
            .unwrap_or(after_fence);
        if let Some(end) = without_lang.rfind("```") {
            return without_lang[..end].trim();
        }
    }

    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && start < end
    {
        return &trimmed[start..=end];
    }

    trimmed
}

/// 调用 AI 并将返回内容反序列化为 `T`；若首次 JSON 解析失败，附带错误信息自动重试一次。
pub async fn chat_json<T: DeserializeOwned>(
    provider: &dyn AiProvider,
    mut req: ChatRequest,
) -> Result<(T, String), AiError> {
    req.json_mode = true;
    let first = provider.chat(req.clone()).await?;
    let first_json = extract_json_block(&first.content);

    match serde_json::from_str::<T>(first_json) {
        Ok(parsed) => Ok((parsed, first.model)),
        Err(first_err) => {
            // 附带解析错误信息重试一次（ARCHITECTURE 6.4）
            req.messages.push(ChatMessage::assistant(first.content));
            req.messages.push(ChatMessage::user(format!(
                "你的输出无法解析为合法 JSON（错误：{first_err}）。请严格只输出合法的 JSON 对象，不要包含任何解释或 Markdown 文本。"
            )));
            let retry = provider.chat(req).await?;
            let retry_json = extract_json_block(&retry.content);
            let parsed = serde_json::from_str::<T>(retry_json).map_err(|e| {
                AiError::new(
                    AiErrorKind::InvalidResponse,
                    format!("structured json parse failed after retry: {e}"),
                )
            })?;
            Ok((parsed, retry.model))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_json_from_fenced_and_prose_responses() {
        let fenced = "```json\n{\"score\": 90}\n```";
        assert_eq!(extract_json_block(fenced), "{\"score\": 90}");

        let prose = "以下是分析结果：\n{\"score\": 85}\n希望对你有帮助。";
        assert_eq!(extract_json_block(prose), "{\"score\": 85}");
    }
}
