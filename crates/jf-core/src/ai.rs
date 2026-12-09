//! AI 模型配置领域类型、Key 掩码与仓储端口（SPEC-ai-gateway 第 3.1 节）。

use serde::{Deserialize, Serialize};

use crate::CoreResult;

/// Key 在 `SecretStore` 中的标准命名。
pub fn secret_key_name(config_id: &str) -> String {
    format!("ai_key:{config_id}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigStatus {
    Untested,
    Ok,
    AuthFailed,
    InsufficientBalance,
    Error,
}

impl ConfigStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Untested => "untested",
            Self::Ok => "ok",
            Self::AuthFailed => "auth_failed",
            Self::InsufficientBalance => "insufficient_balance",
            Self::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "ok" => Self::Ok,
            "auth_failed" => Self::AuthFailed,
            "insufficient_balance" => Self::InsufficientBalance,
            "error" => Self::Error,
            _ => Self::Untested,
        }
    }
}

/// 持久化于本地 SQLite 的模型配置元数据（绝不包含明文 API Key）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiConfigRecord {
    pub id: String,
    pub provider_id: String,
    pub display_name: String,
    pub model_id: String,
    pub key_masked: String,
    pub is_default: bool,
    pub status: ConfigStatus,
    pub last_tested_at: Option<i64>,
    pub custom_base_url: Option<String>,
    #[serde(default)]
    pub custom_protocol: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 模型配置仓储端口（由 `jf-storage` 实现）。
pub trait AiConfigRepository: Send + Sync {
    fn list(&self) -> CoreResult<Vec<AiConfigRecord>>;
    fn get(&self, id: &str) -> CoreResult<Option<AiConfigRecord>>;
    /// 新增或更新配置；当 `record.is_default == true` 时应在事务内清除其他默认标记。
    fn upsert(&self, record: &AiConfigRecord) -> CoreResult<()>;
    /// 在事务内切换唯一默认配置，返回最新配置列表。
    fn set_default(&self, id: &str) -> CoreResult<Vec<AiConfigRecord>>;
    /// 更新最近一次连接测试状态与时间。
    fn update_status(&self, id: &str, status: ConfigStatus, tested_at: i64) -> CoreResult<()>;
    /// 删除配置；若删掉的是默认配置且仍有其他配置，自动将最近更新的一条设为默认，返回最新列表。
    fn delete(&self, id: &str) -> CoreResult<Vec<AiConfigRecord>>;
}

const COMMON_PREFIXES: &[&str] = &["sk-ant-", "sk-", "AIza", "xai-"];

/// 对 API Key 生成脱敏掩码（SPEC 3.1）。
///
/// - 长度 ≤ 8：返回 `"****"`
/// - 命中已知前缀且剩余长度 > 4：`<prefix>****<后4位>`
/// - 其他：`<前3位>****<后4位>`
pub fn mask_api_key(raw: &str, known_prefix: Option<&str>) -> String {
    let trimmed = raw.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "****".to_string();
    }

    let tail: String = chars[chars.len() - 4..].iter().collect();

    let matched_prefix = known_prefix
        .filter(|p| !p.is_empty() && trimmed.starts_with(p))
        .or_else(|| {
            COMMON_PREFIXES
                .iter()
                .copied()
                .find(|p| trimmed.starts_with(p))
        });

    if let Some(prefix) = matched_prefix {
        let prefix_len = prefix.chars().count();
        if chars.len() > prefix_len + 4 {
            return format!("{prefix}****{tail}");
        }
    }

    let head: String = chars[..3].iter().collect();
    format!("{head}****{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_empty_and_short_keys() {
        assert_eq!(mask_api_key("", Some("sk-")), "****");
        assert_eq!(mask_api_key("   ", None), "****");
        assert_eq!(mask_api_key("sk-12345", Some("sk-")), "****");
        assert_eq!(mask_api_key("12345678", None), "****");
    }

    #[test]
    fn masks_known_prefixes() {
        assert_eq!(
            mask_api_key("sk-1234567890abcd", Some("sk-")),
            "sk-****abcd"
        );
        assert_eq!(
            mask_api_key("sk-ant-api03-abcdef1234", Some("sk-ant-")),
            "sk-ant-****1234"
        );
        assert_eq!(
            mask_api_key("AIzaSyA1234567890wxyz", Some("AIza")),
            "AIza****wxyz"
        );
        assert_eq!(
            mask_api_key("xai-9876543210efgh", Some("xai-")),
            "xai-****efgh"
        );
    }

    #[test]
    fn masks_common_prefix_even_without_hint() {
        assert_eq!(mask_api_key("sk-ant-1234567890", None), "sk-ant-****7890");
        assert_eq!(mask_api_key("sk-abcdefghijkl", None), "sk-****ijkl");
    }

    #[test]
    fn masks_unprefixed_and_unicode_keys_safely() {
        assert_eq!(mask_api_key("zhipu_key_123456.abcd", None), "zhi****abcd");
        assert_eq!(mask_api_key("密钥测试字符串1234", None), "密钥测****1234");
    }

    #[test]
    fn secret_key_name_is_prefixed() {
        assert_eq!(secret_key_name("cfg-1"), "ai_key:cfg-1");
    }

    #[test]
    fn status_roundtrip() {
        for status in [
            ConfigStatus::Untested,
            ConfigStatus::Ok,
            ConfigStatus::AuthFailed,
            ConfigStatus::InsufficientBalance,
            ConfigStatus::Error,
        ] {
            assert_eq!(ConfigStatus::parse(status.as_str()), status);
        }
        assert_eq!(ConfigStatus::parse("unknown"), ConfigStatus::Untested);
    }
}
