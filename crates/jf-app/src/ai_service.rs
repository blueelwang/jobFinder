//! 模型配置与 AI 网关编排服务（SPEC-ai-gateway 第 3.4 节）。

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use jf_ai::{
    AiErrorKind, AiProvider, DEFAULT_TIMEOUT, ModelOption, ProviderInfo, Registry,
    TEST_CONNECTION_TIMEOUT, TestResult, build_provider,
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
    /// 测试或 P1 高级设置覆盖 Base URL。
    #[serde(default)]
    pub custom_base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestConnectionInput {
    pub provider_id: String,
    pub model_id: String,
    pub api_key: Option<String>,
    pub config_id: Option<String>,
    #[serde(default)]
    pub custom_base_url: Option<String>,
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

    pub async fn fetch_models(
        &self,
        input: FetchModelsInput,
    ) -> Result<Vec<ModelOption>, AppErrorPayload> {
        let provider_info = self.get_provider(&input.provider_id)?;
        let (api_key, base_url_override) = self.resolve_credentials(
            input.api_key.as_deref(),
            input.config_id.as_deref(),
            input.custom_base_url.as_deref(),
        )?;

        let adapter = build_provider(
            provider_info,
            api_key,
            base_url_override.as_deref(),
            TEST_CONNECTION_TIMEOUT,
        )
        .map_err(|e| AppErrorPayload::from_ai(&e, Some(provider_info)))?;

        let remote = adapter
            .list_models()
            .await
            .map_err(|e| AppErrorPayload::from_ai(&e, Some(provider_info)))?;

        Ok(merge_models(&provider_info.models, remote))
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
        let (api_key, base_url_override) = self.resolve_credentials(
            input.api_key.as_deref(),
            input.config_id.as_deref(),
            input.custom_base_url.as_deref(),
        )?;

        let adapter = build_provider(
            provider_info,
            api_key,
            base_url_override.as_deref(),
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
            .unwrap_or_else(|| provider_info.name.clone());

        let (status, last_tested_at) = if input.tested_ok == Some(true) {
            (ConfigStatus::Ok, Some(now))
        } else if let Some(prev) = &existing {
            if new_key_clean.is_some() || prev.model_id != model_id {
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
            custom_base_url: input
                .custom_base_url
                .or_else(|| existing.as_ref().and_then(|r| r.custom_base_url.clone())),
            created_at: existing.as_ref().map(|r| r.created_at).unwrap_or(now),
            updated_at: now,
        };

        if let Err(err) = self.repo.upsert(&record) {
            // 新建写库失败时回滚安全存储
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
        // 同步清除安全存储中的 Key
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
        let (api_key, base_url) = self.resolve_credentials(None, Some(&cfg.id), None)?;
        let adapter = build_provider(provider_info, api_key, base_url.as_deref(), DEFAULT_TIMEOUT)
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
        inline_key: Option<&str>,
        config_id: Option<&str>,
        explicit_base_url: Option<&str>,
    ) -> Result<(String, Option<String>), AppErrorPayload> {
        if let Some(raw) = inline_key.map(str::trim).filter(|s| !s.is_empty()) {
            return Ok((raw.to_string(), explicit_base_url.map(ToOwned::to_owned)));
        }

        let cid = config_id.ok_or_else(|| {
            AppErrorPayload::new(
                "core.invalid_input",
                "either api_key or config_id must be provided",
            )
        })?;

        let record = self
            .repo
            .get(cid)?
            .ok_or_else(|| AppErrorPayload::new("core.not_found", format!("ai config {cid}")))?;

        let secret = self
            .secrets
            .get(&secret_key_name(cid))?
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AppErrorPayload::new("ai.auth", "stored api key not found in secret store")
            })?;

        let base_url = explicit_base_url
            .map(ToOwned::to_owned)
            .or(record.custom_base_url);

        Ok((secret, base_url))
    }
}

/// 合并内置推荐模型与远端实时模型：保留内置模型的友好文案与推荐排序，追加远端新增模型。
fn merge_models(curated: &[ModelOption], remote: Vec<ModelOption>) -> Vec<ModelOption> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(curated.len() + remote.len());

    for m in curated {
        if seen.insert(m.id.clone()) {
            out.push(m.clone());
        }
    }
    for m in remote {
        if seen.insert(m.id.clone()) {
            out.push(m);
        }
    }
    out
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
