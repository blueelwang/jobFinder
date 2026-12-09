//! 服务商配置表：编译时嵌入 `providers.toml`。

use serde::{Deserialize, Serialize};

const PROVIDERS_TOML: &str = include_str!("../providers.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Domestic,
    Foreign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    OpenaiCompat,
    Anthropic,
    Gemini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    P0,
    P1,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub group: Group,
    pub protocol: Protocol,
    pub base_url: String,
    pub console_url: String,
    #[serde(default)]
    pub key_prefix: Option<String>,
    #[serde(default)]
    pub badges: Vec<String>,
    #[serde(default)]
    pub needs_overseas_network: bool,
    pub order: u32,
    pub priority: Priority,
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
            if !p.base_url.starts_with("https://") {
                return Err(RegistryError(format!("{}: base_url must use https", p.id)));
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
    fn builtin_registry_loads() {
        let r = Registry::builtin().expect("builtin providers.toml must be valid");
        assert!(r.all().len() >= 13);
    }

    #[test]
    fn deepseek_is_recommended_first() {
        let r = Registry::builtin().unwrap();
        let first = r.recommended().unwrap();
        assert_eq!(first.id, "deepseek");
        assert!(first.badges.iter().any(|b| b == "新手推荐"));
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
        let dup = r#"
            [[provider]]
            id = "a"
            name = "A"
            group = "domestic"
            protocol = "openai_compat"
            base_url = "https://a"
            console_url = "https://a"
            order = 1
            priority = "p0"
            [[provider]]
            id = "a"
            name = "A2"
            group = "domestic"
            protocol = "openai_compat"
            base_url = "https://a2"
            console_url = "https://a2"
            order = 2
            priority = "p0"
        "#;
        assert!(Registry::from_toml(dup).is_err());
        assert!(
            Registry::from_toml(&dup.replace("https://a2", "http://a2").replace(
                "id = \"a\"\n            name = \"A2\"",
                "id = \"b\"\n            name = \"A2\""
            ))
            .is_err()
        );
    }

    #[test]
    fn key_hints() {
        let r = Registry::builtin().unwrap();
        let ds = r.get("deepseek").unwrap();
        assert_eq!(ds.key_hint("sk-abc123"), None);
        assert_eq!(ds.key_hint(""), Some("key.empty"));
        assert_eq!(ds.key_hint("sk-abc 123"), Some("key.contains_whitespace"));
        assert_eq!(ds.key_hint("abc123"), Some("key.unexpected_prefix"));
        // 无前缀约束的服务商不提示前缀问题
        assert_eq!(r.get("zhipu").unwrap().key_hint("abc.def"), None);
    }
}
