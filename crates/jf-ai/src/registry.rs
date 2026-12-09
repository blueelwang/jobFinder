//! 服务商配置表：编译时嵌入 `providers.toml`。

use serde::{Deserialize, Serialize};

use crate::types::ModelOption;

const PROVIDERS_TOML: &str = include_str!("../providers.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Domestic,
    Foreign,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    OpenaiCompat,
    Anthropic,
    Gemini,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenaiCompat => "openai_compat",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "openai_compat" => Some(Self::OpenaiCompat),
            "anthropic" => Some(Self::Anthropic),
            "gemini" => Some(Self::Gemini),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    P0,
    P1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub group: Group,
    pub protocol: Protocol,
    pub base_url: String,
    pub console_url: String,
    pub billing_url: String,
    #[serde(default)]
    pub key_prefix: Option<String>,
    #[serde(default)]
    pub badges: Vec<String>,
    #[serde(default)]
    pub needs_overseas_network: bool,
    /// 为 true 时表示第三方中转站 / 自定义服务商，需要用户填写 Base URL。
    #[serde(default)]
    pub requires_base_url: bool,
    pub order: u32,
    pub priority: Priority,
    #[serde(default)]
    pub tutorial_steps: Vec<String>,
    #[serde(default)]
    pub models: Vec<ModelOption>,
}

impl ProviderInfo {
    /// 本地格式提示（PRD MC-3）：返回 `None` 表示未发现问题。
    pub fn key_hint(&self, key: &str) -> Option<&'static str> {
        if key.trim().is_empty() {
            return Some("key.empty");
        }
        if key.chars().any(char::is_whitespace) {
            return Some("key.contains_whitespace");
        }
        match &self.key_prefix {
            Some(prefix) if !key.starts_with(prefix.as_str()) => Some("key.unexpected_prefix"),
            _ => None,
        }
    }

    /// 默认推荐模型（若无显式标记则回退第一项）。
    pub fn recommended_model(&self) -> Option<&ModelOption> {
        self.models
            .iter()
            .find(|m| m.recommended)
            .or_else(|| self.models.first())
    }
}

#[derive(Deserialize)]
struct File {
    provider: Vec<ProviderInfo>,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid providers.toml: {0}")]
pub struct RegistryError(String);

/// 已排序（按 `order`）的服务商列表。
#[derive(Debug, Clone)]
pub struct Registry {
    providers: Vec<ProviderInfo>,
}

impl Registry {
    /// 加载内置配置表。
    pub fn builtin() -> Result<Self, RegistryError> {
        Self::from_toml(PROVIDERS_TOML)
    }

    pub fn from_toml(src: &str) -> Result<Self, RegistryError> {
        let mut file: File = toml::from_str(src).map_err(|e| RegistryError(e.to_string()))?;
        file.provider.sort_by_key(|p| p.order);

        let mut seen = std::collections::HashSet::new();
        for p in &file.provider {
            if !seen.insert(p.id.as_str()) {
                return Err(RegistryError(format!("duplicate provider id: {}", p.id)));
            }
            for (field, url) in [
                ("base_url", &p.base_url),
                ("console_url", &p.console_url),
                ("billing_url", &p.billing_url),
            ] {
                if !url.starts_with("https://") {
                    return Err(RegistryError(format!("{}: {field} must use https", p.id)));
                }
            }
            if p.description.trim().is_empty() {
                return Err(RegistryError(format!("{}: description is empty", p.id)));
            }
            if p.tutorial_steps.is_empty() {
                return Err(RegistryError(format!("{}: tutorial_steps is empty", p.id)));
            }
            if !p.requires_base_url && p.models.is_empty() {
                return Err(RegistryError(format!("{}: models is empty", p.id)));
            }
        }
        Ok(Self {
            providers: file.provider,
        })
    }

    pub fn all(&self) -> &[ProviderInfo] {
        &self.providers
    }

    pub fn get(&self, id: &str) -> Option<&ProviderInfo> {
        self.providers.iter().find(|p| p.id == id)
    }

    /// 新手默认推荐的服务商（排序第一）。
    pub fn recommended(&self) -> Option<&ProviderInfo> {
        self.providers.first()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_loads_and_has_tutorials_and_models() {
        let r = Registry::builtin().expect("builtin providers.toml must be valid");
        assert!(r.all().len() >= 13);
        for p in r.all() {
            assert!(!p.description.is_empty(), "{} missing description", p.id);
            assert!(!p.tutorial_steps.is_empty(), "{} missing tutorial", p.id);
            if !p.requires_base_url {
                assert!(
                    p.models.iter().any(|m| m.recommended),
                    "{} must have at least one recommended model",
                    p.id
                );
            }
        }
        let relay = r.get("custom_relay").expect("custom_relay must exist");
        assert!(relay.requires_base_url);
        assert_eq!(relay.group, Group::Custom);
    }

    #[test]
    fn deepseek_is_recommended_first() {
        let r = Registry::builtin().unwrap();
        let first = r.recommended().unwrap();
        assert_eq!(first.id, "deepseek");
        assert!(first.badges.iter().any(|b| b == "新手推荐"));
        assert_eq!(first.recommended_model().unwrap().id, "deepseek-chat");
    }

    #[test]
    fn volcengine_tutorial_mentions_endpoint_id() {
        let r = Registry::builtin().unwrap();
        let volc = r.get("volcengine").unwrap();
        assert!(volc.tutorial_steps.iter().any(|s| s.contains("ep-")));
    }

    #[test]
    fn domestic_providers_come_before_foreign() {
        let r = Registry::builtin().unwrap();
        let first_foreign = r
            .all()
            .iter()
            .position(|p| p.group == Group::Foreign)
            .unwrap();
        assert!(
            r.all()[first_foreign..]
                .iter()
                .all(|p| p.group == Group::Foreign)
        );
    }

    #[test]
    fn p0_providers_match_prd() {
        let r = Registry::builtin().unwrap();
        let mut p0: Vec<&str> = r
            .all()
            .iter()
            .filter(|p| p.priority == Priority::P0)
            .map(|p| p.id.as_str())
            .collect();
        p0.sort_unstable();
        assert_eq!(
            p0,
            [
                "anthropic",
                "bailian",
                "custom_relay",
                "deepseek",
                "gemini",
                "moonshot",
                "openai",
                "volcengine",
                "xai",
                "zhipu"
            ]
        );
    }

    #[test]
    fn foreign_providers_flag_overseas_network() {
        let r = Registry::builtin().unwrap();
        for p in r.all().iter().filter(|p| p.group == Group::Foreign) {
            assert!(
                p.needs_overseas_network,
                "{} should need overseas network",
                p.id
            );
        }
    }

    #[test]
    fn rejects_duplicates_and_plain_http() {
        let base = r#"
            [[provider]]
            id = "a"
            name = "A"
            description = "desc"
            group = "domestic"
            protocol = "openai_compat"
            base_url = "https://a"
            console_url = "https://a"
            billing_url = "https://a"
            order = 1
            priority = "p0"
            tutorial_steps = ["step 1"]
            [[provider.models]]
            id = "m1"
            name = "M1"
            recommended = true
        "#;
        let dup = format!("{base}\n{base}");
        assert!(Registry::from_toml(&dup).is_err());

        let http = base.replace("https://a", "http://a");
        assert!(Registry::from_toml(&http).is_err());
    }

    #[test]
    fn key_hints() {
        let r = Registry::builtin().unwrap();
        let ds = r.get("deepseek").unwrap();
        assert_eq!(ds.key_hint("sk-abc123"), None);
        assert_eq!(ds.key_hint(""), Some("key.empty"));
        assert_eq!(ds.key_hint("sk-abc 123"), Some("key.contains_whitespace"));
        assert_eq!(ds.key_hint("abc123"), Some("key.unexpected_prefix"));
        assert_eq!(r.get("zhipu").unwrap().key_hint("abc.def"), None);
    }
}
