//! 应用组装根与门面 API（ARCHITECTURE 第 3.1、9 节）。
//!
//! 各平台壳层（Tauri 桌面 / 移动 / CLI）只与 `AppFacade` 交互，不在壳层中编写业务逻辑。

pub mod ai_service;
pub mod error;

use std::path::Path;
use std::sync::Arc;

use jf_ai::{ModelOption, ProviderInfo, Registry, TestResult};
use jf_core::ai::{AiConfigRecord, AiConfigRepository};
use jf_core::ports::{InMemorySecretStore, SecretStore};
use jf_sources::{SourceDescriptor, builtin_sources};
use jf_storage::{Database, SqliteAiConfigRepository};
use serde::{Deserialize, Serialize};

pub use ai_service::{
    AiService, FetchModelsInput, SaveConfigInput, TestConnectionInput, ValidateKeyResult,
};
pub use error::{AppErrorDetail, AppErrorPayload};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("failed to initialize app: {0}")]
    Init(String),
}

/// 应用概览，用于验证前后端 IPC 联通与展示初始状态。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub providers: Vec<ProviderInfo>,
    pub sources: Vec<SourceDescriptor>,
}

pub struct AppFacade {
    ai: AiService,
}

impl AppFacade {
    /// 使用本地 SQLite 文件与平台 `SecretStore` 初始化（生产桌面/移动壳层入口）。
    pub fn init_sqlite(db_path: &Path, secrets: Arc<dyn SecretStore>) -> Result<Self, AppError> {
        let db = Arc::new(Database::open(db_path).map_err(|e| AppError::Init(e.to_string()))?);
        let repo = Arc::new(SqliteAiConfigRepository::new(db));
        Self::init_with_deps(repo, secrets)
    }

    /// 内存 SQLite + 内存 `SecretStore`，用于测试与无状态预览。
    pub fn init_in_memory() -> Result<Self, AppError> {
        let db = Arc::new(Database::open_in_memory().map_err(|e| AppError::Init(e.to_string()))?);
        let repo = Arc::new(SqliteAiConfigRepository::new(db));
        let secrets = Arc::new(InMemorySecretStore::new());
        Self::init_with_deps(repo, secrets)
    }

    pub fn init_with_deps(
        ai_repo: Arc<dyn AiConfigRepository>,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, AppError> {
        let ai_registry = Registry::builtin().map_err(|e| AppError::Init(e.to_string()))?;
        let ai = AiService::new(ai_registry, ai_repo, secrets);
        Ok(Self { ai })
    }

    pub fn app_info(&self) -> AppInfo {
        AppInfo {
            name: "JobFinder".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            providers: self.ai.list_providers(),
            sources: builtin_sources(),
        }
    }

    // ---------- ai-gateway 门面 ----------

    pub fn ai_list_providers(&self) -> Vec<ProviderInfo> {
        self.ai.list_providers()
    }

    pub fn ai_list_configs(&self) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
        self.ai.list_configs()
    }

    pub fn ai_validate_key_format(
        &self,
        provider_id: &str,
        api_key: &str,
    ) -> Result<ValidateKeyResult, AppErrorPayload> {
        self.ai.validate_key_format(provider_id, api_key)
    }

    pub async fn ai_fetch_models(
        &self,
        input: FetchModelsInput,
    ) -> Result<Vec<ModelOption>, AppErrorPayload> {
        self.ai.fetch_models(input).await
    }

    pub async fn ai_test_connection(
        &self,
        input: TestConnectionInput,
    ) -> Result<TestResult, AppErrorPayload> {
        self.ai.test_connection(input).await
    }

    pub fn ai_save_config(
        &self,
        input: SaveConfigInput,
    ) -> Result<AiConfigRecord, AppErrorPayload> {
        self.ai.save_config(input)
    }

    pub fn ai_set_default_config(
        &self,
        config_id: &str,
    ) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
        self.ai.set_default_config(config_id)
    }

    pub fn ai_delete_config(
        &self,
        config_id: &str,
    ) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
        self.ai.delete_config(config_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jf_core::ai::{ConfigStatus, secret_key_name};
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn init_and_info_succeeds() {
        let app = AppFacade::init_in_memory().expect("init must succeed");
        let info = app.app_info();
        assert_eq!(info.name, "JobFinder");
        assert!(!info.providers.is_empty());
        assert_eq!(info.providers[0].id, "deepseek");
        assert_eq!(info.sources.len(), 2);
    }

    #[tokio::test]
    async fn full_ai_config_lifecycle_with_wiremock_and_secret_isolation() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let repo = Arc::new(SqliteAiConfigRepository::new(db));
        let secrets = Arc::new(InMemorySecretStore::new());
        let app = AppFacade::init_with_deps(repo, secrets.clone()).unwrap();

        let server = MockServer::start().await;
        let secret_key = "sk-deepseek-secret-987654";

        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .and(header("authorization", format!("Bearer {secret_key}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "model": "deepseek-chat",
                "choices": [{ "message": { "content": "OK" }, "finish_reason": "stop" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/models"))
            .and(header("authorization", format!("Bearer {secret_key}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [
                    { "id": "deepseek-chat" },
                    { "id": "deepseek-new-preview" }
                ]
            })))
            .mount(&server)
            .await;

        // 1. 拉取远端模型并与内置推荐合并
        let models = app
            .ai_fetch_models(FetchModelsInput {
                provider_id: "deepseek".into(),
                api_key: Some(secret_key.into()),
                config_id: None,
                custom_base_url: Some(server.uri()),
            })
            .await
            .unwrap();
        assert_eq!(models[0].id, "deepseek-chat");
        assert!(models[0].recommended);
        assert!(models.iter().any(|m| m.id == "deepseek-new-preview"));

        // 2. 向导测试连接
        let test_res = app
            .ai_test_connection(TestConnectionInput {
                provider_id: "deepseek".into(),
                model_id: "deepseek-chat".into(),
                api_key: Some(secret_key.into()),
                config_id: None,
                custom_base_url: Some(server.uri()),
            })
            .await
            .unwrap();
        assert_eq!(test_res.model, "deepseek-chat");

        // 3. 保存首个配置（自动默认 + 掩码 + Key 进入 SecretStore）
        let saved = app
            .ai_save_config(SaveConfigInput {
                id: None,
                provider_id: "deepseek".into(),
                display_name: None,
                model_id: "deepseek-chat".into(),
                api_key: Some(secret_key.into()),
                set_default: None,
                custom_base_url: Some(server.uri()),
                tested_ok: Some(true),
            })
            .unwrap();
        assert!(saved.is_default);
        assert_eq!(saved.key_masked, "sk-****7654");
        assert_eq!(saved.status, ConfigStatus::Ok);
        assert_eq!(
            secrets.get(&secret_key_name(&saved.id)).unwrap().as_deref(),
            Some(secret_key)
        );

        // 4. 编辑模型但不传 Key -> 保留原 Key，状态重置为 Untested
        let edited = app
            .ai_save_config(SaveConfigInput {
                id: Some(saved.id.clone()),
                provider_id: "deepseek".into(),
                display_name: Some("主力 DeepSeek".into()),
                model_id: "deepseek-reasoner".into(),
                api_key: None,
                set_default: None,
                custom_base_url: None,
                tested_ok: None,
            })
            .unwrap();
        assert_eq!(edited.display_name, "主力 DeepSeek");
        assert_eq!(edited.key_masked, "sk-****7654");
        assert_eq!(edited.status, ConfigStatus::Untested);
        assert_eq!(
            secrets.get(&secret_key_name(&saved.id)).unwrap().as_deref(),
            Some(secret_key)
        );

        // 5. 管理页按 config_id 复测 -> 更新状态为 Ok
        app.ai_test_connection(TestConnectionInput {
            provider_id: "deepseek".into(),
            model_id: "deepseek-reasoner".into(),
            api_key: None,
            config_id: Some(saved.id.clone()),
            custom_base_url: None,
        })
        .await
        .unwrap();
        let after_retest = app.ai_list_configs().unwrap();
        assert_eq!(after_retest[0].status, ConfigStatus::Ok);

        // 6. 删除配置同步清除 SecretStore
        let after_del = app.ai_delete_config(&saved.id).unwrap();
        assert!(after_del.is_empty());
        assert_eq!(secrets.get(&secret_key_name(&saved.id)).unwrap(), None);
    }

    #[tokio::test]
    async fn retest_failure_updates_config_status_and_attaches_provider_detail() {
        let app = AppFacade::init_in_memory().unwrap();
        let server = MockServer::start().await;

        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(
                ResponseTemplate::new(402)
                    .set_body_string(r#"{"error":{"message":"Insufficient Balance"}}"#),
            )
            .mount(&server)
            .await;

        let saved = app
            .ai_save_config(SaveConfigInput {
                id: None,
                provider_id: "deepseek".into(),
                display_name: None,
                model_id: "deepseek-chat".into(),
                api_key: Some("sk-1234567890abcd".into()),
                set_default: Some(true),
                custom_base_url: Some(server.uri()),
                tested_ok: None,
            })
            .unwrap();

        let err = app
            .ai_test_connection(TestConnectionInput {
                provider_id: "deepseek".into(),
                model_id: "deepseek-chat".into(),
                api_key: None,
                config_id: Some(saved.id.clone()),
                custom_base_url: None,
            })
            .await
            .unwrap_err();

        assert_eq!(err.code, "ai.insufficient_balance");
        assert!(
            err.detail
                .as_ref()
                .and_then(|d| d.billing_url.as_deref())
                .is_some()
        );
        let configs = app.ai_list_configs().unwrap();
        assert_eq!(configs[0].status, ConfigStatus::InsufficientBalance);
    }
}
