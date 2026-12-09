//! 模型配置与 AI 网关编排服务（SPEC-ai-gateway 第 3.4 节）。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use jf_ai::{
    AiErrorKind, AiProvider, DEFAULT_TIMEOUT, ModelOption, Protocol, ProviderInfo, Registry,
    TEST_CONNECTION_TIMEOUT, TestResult, build_provider_with_protocol,
};
use jf_core::ai::{
    AiConfigRecord, AiConfigRepository, ConfigStatus, mask_api_key, secret_key_name,
};
use jf_core::ports::SecretStore;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::AppErrorPayload;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidateKeyResult {
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchModelsInput {
    pub provider_id: String,
    pub api_key: Option<String>,
    pub config_id: Option<String>,
    /// 第三方中转站或高级设置覆盖的 Base URL。
    #[serde(default)]
    pub custom_base_url: Option<String>,
    /// 第三方中转站自定义协议（`openai_compat` | `anthropic` | `gemini`）。
    #[serde(default)]
    pub custom_protocol: Option<Protocol>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestConnectionInput {
    pub provider_id: String,
    pub model_id: String,
    pub api_key: Option<String>,
    pub config_id: Option<String>,
    #[serde(default)]
    pub custom_base_url: Option<String>,
    #[serde(default)]
    pub custom_protocol: Option<Protocol>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveConfigInput {
    pub id: Option<String>,
    pub provider_id: String,
    pub display_name: Option<String>,
    pub model_id: String,
    pub api_key: Option<String>,
    pub set_default: Option<bool>,
    #[serde(default)]
    pub custom_base_url: Option<String>,
    #[serde(default)]
    pub custom_protocol: Option<Protocol>,
    /// 向导测通后保存可直接写入最新测试状态。
    #[serde(default)]
    pub tested_ok: Option<bool>,
}

pub struct AiService {
    registry: Registry,
    repo: Arc<dyn AiConfigRepository>,
    secrets: Arc<dyn SecretStore>,
}

impl AiService {
    pub fn new(
        registry: Registry,
        repo: Arc<dyn AiConfigRepository>,
        secrets: Arc<dyn SecretStore>,
    ) -> Self {
        Self {
            registry,
            repo,
            secrets,
        }
    }

    pub fn list_providers(&self) -> Vec<ProviderInfo> {
        self.registry.all().to_vec()
    }

    pub fn list_configs(&self) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
        Ok(self.repo.list()?)
    }

    pub fn validate_key_format(
        &self,
        provider_id: &str,
        api_key: &str,
    ) -> Result<ValidateKeyResult, AppErrorPayload> {
        let provider = self.get_provider(provider_id)?;
        Ok(ValidateKeyResult {
            hint: provider.key_hint(api_key).map(ToOwned::to_owned),
        })
    }

    /// 实时从官网或第三方中转站拉取最新模型列表。
    /// 仅返回远端真实存在的模型，不会混入过期的内置写死型号。
    pub async fn fetch_models(
        &self,
        input: FetchModelsInput,
    ) -> Result<Vec<ModelOption>, AppErrorPayload> {
        let provider_info = self.get_provider(&input.provider_id)?;
        let (api_key, base_url_override, protocol_override) = self.resolve_credentials(
            provider_info,
            input.api_key.as_deref(),
            input.config_id.as_deref(),
            input.custom_base_url.as_deref(),
            input.custom_protocol,
        )?;

        let adapter = build_provider_with_protocol(
            provider_info,
            api_key,
            base_url_override.as_deref(),
            protocol_override,
            TEST_CONNECTION_TIMEOUT,
        )
        .map_err(|e| AppErrorPayload::from_ai(&e, Some(provider_info)))?;

        let remote = adapter
            .list_models()
            .await
            .map_err(|e| AppErrorPayload::from_ai(&e, Some(provider_info)))?;

        Ok(enrich_live_models(&provider_info.models, remote))
    }

    pub async fn test_connection(
        &self,
        input: TestConnectionInput,
    ) -> Result<TestResult, AppErrorPayload> {
        let model_id = input.model_id.trim();
        if model_id.is_empty() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "model_id must not be empty",
            ));
        }

        let provider_info = self.get_provider(&input.provider_id)?;
        let (api_key, base_url_override, protocol_override) = self.resolve_credentials(
            provider_info,
            input.api_key.as_deref(),
            input.config_id.as_deref(),
            input.custom_base_url.as_deref(),
            input.custom_protocol,
        )?;

        let adapter = build_provider_with_protocol(
            provider_info,
            api_key,
            base_url_override.as_deref(),
            protocol_override,
            TEST_CONNECTION_TIMEOUT,
        )
        .map_err(|e| AppErrorPayload::from_ai(&e, Some(provider_info)))?;

        let now = now_unix();
        match adapter.test_connection(model_id).await {
            Ok(result) => {
                if let Some(config_id) = input.config_id.as_deref() {
                    let _ = self.repo.update_status(config_id, ConfigStatus::Ok, now);
                }
                Ok(result)
            }
            Err(err) => {
                if let Some(config_id) = input.config_id.as_deref() {
                    let status = match err.kind {
                        AiErrorKind::Auth => ConfigStatus::AuthFailed,
                        AiErrorKind::InsufficientBalance => ConfigStatus::InsufficientBalance,
                        _ => ConfigStatus::Error,
                    };
                    let _ = self.repo.update_status(config_id, status, now);
                }
                Err(AppErrorPayload::from_ai(&err, Some(provider_info)))
            }
        }
    }

    pub fn save_config(&self, input: SaveConfigInput) -> Result<AiConfigRecord, AppErrorPayload> {
        let provider_info = self.get_provider(&input.provider_id)?;
        let model_id = input.model_id.trim().to_string();
        if model_id.is_empty() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "model_id must not be empty",
            ));
        }

        let now = now_unix();
        let existing = match input.id.as_deref() {
            Some(id) => Some(self.repo.get(id)?.ok_or_else(|| {
                AppErrorPayload::new("core.not_found", format!("ai config {id}"))
            })?),
            None => None,
        };

        let custom_base_url = normalize_base_url(
            input
                .custom_base_url
                .as_deref()
                .or_else(|| existing.as_ref().and_then(|r| r.custom_base_url.as_deref())),
        )?;
        if provider_info.requires_base_url && custom_base_url.is_none() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "第三方中转站必须填写接口地址（Base URL，以 http:// 或 https:// 开头）",
            ));
        }

        let custom_protocol = input
            .custom_protocol
            .map(|p| p.as_str().to_string())
            .or_else(|| existing.as_ref().and_then(|r| r.custom_protocol.clone()));

        let is_new = existing.is_none();
        let config_id = existing
            .as_ref()
            .map(|r| r.id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());

        let new_key_clean = input
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let key_masked = match (new_key_clean, &existing) {
            (Some(raw_key), _) => {
                self.secrets.set(&secret_key_name(&config_id), raw_key)?;
                mask_api_key(raw_key, provider_info.key_prefix.as_deref())
            }
            (None, Some(prev)) => prev.key_masked.clone(),
            (None, None) => {
                return Err(AppErrorPayload::new(
                    "core.invalid_input",
                    "api_key is required for new config",
                ));
            }
        };

        let existing_count = self.repo.list()?.len();
        let is_default = match input.set_default {
            Some(v) => v,
            None => existing
                .as_ref()
                .map(|r| r.is_default)
                .unwrap_or(existing_count == 0),
        };

        let display_name = input
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| existing.as_ref().map(|r| r.display_name.clone()))
            .unwrap_or_else(|| {
                if provider_info.requires_base_url
                    && let Some(host) = custom_base_url.as_deref().and_then(extract_host)
                {
                    return format!("中转站（{host}）");
                }
                provider_info.name.clone()
            });

        let (status, last_tested_at) = if input.tested_ok == Some(true) {
            (ConfigStatus::Ok, Some(now))
        } else if let Some(prev) = &existing {
            if new_key_clean.is_some()
                || prev.model_id != model_id
                || prev.custom_base_url != custom_base_url
                || prev.custom_protocol != custom_protocol
            {
                (ConfigStatus::Untested, None)
            } else {
                (prev.status, prev.last_tested_at)
            }
        } else {
            (ConfigStatus::Untested, None)
        };

        let record = AiConfigRecord {
            id: config_id.clone(),
            provider_id: provider_info.id.clone(),
            display_name,
            model_id,
            key_masked,
            is_default,
            status,
            last_tested_at,
            custom_base_url,
            custom_protocol,
            created_at: existing.as_ref().map(|r| r.created_at).unwrap_or(now),
            updated_at: now,
        };

        if let Err(err) = self.repo.upsert(&record) {
            if is_new {
                let _ = self.secrets.delete(&secret_key_name(&config_id));
            }
            return Err(err.into());
        }

        Ok(record)
    }

    pub fn set_default_config(
        &self,
        config_id: &str,
    ) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
        Ok(self.repo.set_default(config_id)?)
    }

    pub fn delete_config(&self, config_id: &str) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
        let remaining = self.repo.delete(config_id)?;
        let _ = self.secrets.delete(&secret_key_name(config_id));
        Ok(remaining)
    }

    /// 解析当前默认（或首条可用）AI 配置，返回协议适配器、模型 ID 与服务商信息。
    pub fn resolve_default_provider(
        &self,
    ) -> Result<(Arc<dyn AiProvider>, String, ProviderInfo), AppErrorPayload> {
        let configs = self.repo.list()?;
        let cfg = configs
            .iter()
            .find(|c| c.is_default)
            .or_else(|| configs.first())
            .ok_or_else(|| {
                AppErrorPayload::new(
                    "ai.not_configured",
                    "请先在「模型配置」中配置一个可用的 AI 模型",
                )
            })?;

        let provider_info = self.get_provider(&cfg.provider_id)?;
        let (api_key, base_url, protocol_override) =
            self.resolve_credentials(provider_info, None, Some(&cfg.id), None, None)?;
        let adapter = build_provider_with_protocol(
            provider_info,
            api_key,
            base_url.as_deref(),
            protocol_override,
            DEFAULT_TIMEOUT,
        )
        .map_err(|e| AppErrorPayload::from_ai(&e, Some(provider_info)))?;

        Ok((adapter, cfg.model_id.clone(), provider_info.clone()))
    }

    fn get_provider(&self, provider_id: &str) -> Result<&ProviderInfo, AppErrorPayload> {
        self.registry.get(provider_id).ok_or_else(|| {
            AppErrorPayload::new("core.not_found", format!("unknown provider {provider_id}"))
        })
    }

    fn resolve_credentials(
        &self,
        provider_info: &ProviderInfo,
        inline_key: Option<&str>,
        config_id: Option<&str>,
        explicit_base_url: Option<&str>,
        explicit_protocol: Option<Protocol>,
    ) -> Result<(String, Option<String>, Option<Protocol>), AppErrorPayload> {
        let existing_record = match config_id {
            Some(cid) => Some(self.repo.get(cid)?.ok_or_else(|| {
                AppErrorPayload::new("core.not_found", format!("ai config {cid}"))
            })?),
            None => None,
        };

        let api_key = if let Some(raw) = inline_key.map(str::trim).filter(|s| !s.is_empty()) {
            raw.to_string()
        } else if let Some(ref rec) = existing_record {
            self.secrets
                .get(&secret_key_name(&rec.id))?
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    AppErrorPayload::new("ai.auth", "stored api key not found in secret store")
                })?
        } else {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "either api_key or config_id must be provided",
            ));
        };

        let base_url = normalize_base_url(explicit_base_url.or_else(|| {
            existing_record
                .as_ref()
                .and_then(|r| r.custom_base_url.as_deref())
        }))?;

        if provider_info.requires_base_url && base_url.is_none() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "第三方中转站必须填写接口地址（Base URL，以 http:// 或 https:// 开头）",
            ));
        }

        let protocol = explicit_protocol.or_else(|| {
            existing_record
                .as_ref()
                .and_then(|r| r.custom_protocol.as_deref())
                .and_then(Protocol::parse)
        });

        Ok((api_key, base_url, protocol))
    }
}

fn normalize_base_url(raw: Option<&str>) -> Result<Option<String>, AppErrorPayload> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !s.starts_with("https://") && !s.starts_with("http://") {
        return Err(AppErrorPayload::new(
            "core.invalid_input",
            "接口地址（Base URL）必须以 https:// 或 http:// 开头",
        ));
    }
    Ok(Some(s.trim_end_matches('/').to_string()))
}

fn extract_host(url: &str) -> Option<&str> {
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = without_scheme.split('/').next()?;
    if host.is_empty() { None } else { Some(host) }
}

/// 仅保留远端真实返回的模型列表；若某个远端模型匹配内置元信息则补充友好名称与徽标。
fn enrich_live_models(curated: &[ModelOption], remote: Vec<ModelOption>) -> Vec<ModelOption> {
    let curated_map: HashMap<&str, &ModelOption> =
        curated.iter().map(|m| (m.id.as_str(), m)).collect();

    let mut out: Vec<ModelOption> = remote
        .into_iter()
        .map(|mut m| {
            if let Some(meta) = curated_map.get(m.id.as_str()) {
                m.name = meta.name.clone();
                m.badges = meta.badges.clone();
                m.estimated_cost_hint = meta.estimated_cost_hint.clone();
                m.recommended = meta.recommended;
            }
            m
        })
        .collect();

    out.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
