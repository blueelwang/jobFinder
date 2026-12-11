//! 端口（trait）：由外层 crate 或平台壳层实现。
//! 详见 docs/ARCHITECTURE.md 第 3.2 节。

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::domain::{Job, SourceId, SourceJobId};

// ---------- 职位源 ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JobQuery {
    pub keyword: String,
    pub city: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobPage {
    pub jobs: Vec<Job>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionStatus {
    LoggedIn,
    LoggedOut,
}

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// 出现验证码 / 风控，需要用户本人在可见窗口中处理。不做任何自动绕过。
    #[error("needs user action")]
    NeedsUserAction,
    #[error("not logged in")]
    NotLoggedIn,
    /// 触发本地节流上限。
    #[error("rate limited by local throttle")]
    Throttled,
    #[error("parse error: {0}")]
    Parse(String),
    #[error("browser error: {0}")]
    Browser(String),
}

#[async_trait]
pub trait JobSource: Send + Sync {
    fn id(&self) -> SourceId;
    async fn session(&self) -> Result<SessionStatus, SourceError>;
    async fn search(&self, query: &JobQuery, page: u32) -> Result<JobPage, SourceError>;
    async fn detail(&self, id: &SourceJobId) -> Result<Job, SourceError>;
    /// 原平台职位页链接，用于"去原平台沟通 / 投递"。
    fn job_url(&self, id: &SourceJobId) -> String;
}

// ---------- 平台能力（壳层实现） ----------

/// 在用户登录的 WebView 中加载页面并抽取页面已呈现的数据。
#[async_trait]
pub trait BrowserPort: Send + Sync {
    /// 打开可见的登录窗口，由用户本人登录。
    async fn open_login(&self, url: &str) -> Result<(), SourceError>;
    /// 打开原平台职位页面供用户本人沟通/投递：
    /// - 桌面端：在 JobFinder 内置浏览器窗口中打开（共享已登录会话，不授予 IPC 权限）。
    /// - 移动端（Android / iOS）：通过系统 App Link / Intent 调起招聘平台原生 App（未安装则回退浏览器）。
    async fn open_job_page(&self, url: &str, _title: Option<&str>) -> Result<(), SourceError> {
        self.open_login(url).await
    }
    /// 加载页面并执行抽取脚本，返回脚本输出的 JSON 字符串。
    async fn load_and_extract(&self, url: &str, script: &str) -> Result<String, SourceError>;
}

/// 系统安全存储（钥匙串 / 凭据管理器 / Keystore）。
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, key: &str, value: &str) -> Result<(), SecretError>;
    fn delete(&self, key: &str) -> Result<(), SecretError>;
}

#[derive(Debug, thiserror::Error)]
#[error("secret store error: {0}")]
pub struct SecretError(pub String);

/// 内存安全存储：用于单元测试及开发调试（生产环境必须使用系统安全存储）。
#[derive(Debug, Default)]
pub struct InMemorySecretStore {
    inner: std::sync::Mutex<std::collections::HashMap<String, String>>,
}

impl InMemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for InMemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| SecretError("lock poisoned".into()))?;
        Ok(guard.get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| SecretError("lock poisoned".into()))?;
        guard.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| SecretError("lock poisoned".into()))?;
        guard.remove(key);
        Ok(())
    }
}
