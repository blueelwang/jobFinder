//! 应用组装根与门面 API（ARCHITECTURE 第 3.1、9 节）。
//!
//! 各平台壳层（Tauri 桌面 / 移动 / CLI）只与 `AppFacade` 交互，不在壳层中编写业务逻辑。

use jf_ai::{ProviderInfo, Registry};
use jf_sources::{SourceDescriptor, builtin_sources};
use serde::{Deserialize, Serialize};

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
    ai_registry: Registry,
}

impl AppFacade {
    pub fn init() -> Result<Self, AppError> {
        let ai_registry = Registry::builtin().map_err(|e| AppError::Init(e.to_string()))?;
        Ok(Self { ai_registry })
    }

    pub fn app_info(&self) -> AppInfo {
        AppInfo {
            name: "JobFinder".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            providers: self.ai_registry.all().to_vec(),
            sources: builtin_sources(),
        }
    }

    pub fn ai_list_providers(&self) -> Vec<ProviderInfo> {
        self.ai_registry.all().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_and_info_succeeds() {
        let app = AppFacade::init().expect("AppFacade::init must succeed");
        let info = app.app_info();
        assert_eq!(info.name, "JobFinder");
        assert!(!info.providers.is_empty());
        assert_eq!(info.providers[0].id, "deepseek");
        assert_eq!(info.sources.len(), 2);
    }
}
