//! 招聘平台适配器（PRD 4.2，ARCHITECTURE 第 7 节）。
//!
//! 提供 BOSS 直聘（`boss`）与中华英才网（`chinahr`）适配器、本地节流器、
//! 中文薪资/年限/学历解析函数与统一的 `SourceRegistry` 注册表。

pub mod boss;
pub mod chinahr;
pub mod parser;
pub mod throttle;

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use jf_core::domain::{Job, SourceId, SourceJobId};
use jf_core::features::StoredJob;
use jf_core::ports::{BrowserPort, JobQuery, JobSource, SourceError};
use jf_core::profile::job_dedup_key;
use serde::{Deserialize, Serialize};

pub use boss::BossZhipinSource;
pub use chinahr::ChinaHrSource;
pub use throttle::{RequestThrottle, ThrottleConfig};

use crate::parser::now_unix_secs;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDescriptor {
    pub id: SourceId,
    pub name: String,
    pub login_url: String,
    pub enabled_in_mvp: bool,
}

/// 返回系统支持的招聘平台列表。
pub fn builtin_sources() -> Vec<SourceDescriptor> {
    vec![
        SourceDescriptor {
            id: SourceId(boss::SOURCE_ID.into()),
            name: "BOSS 直聘".into(),
            login_url: boss::LOGIN_URL.into(),
            enabled_in_mvp: true,
        },
        SourceDescriptor {
            id: SourceId(chinahr::SOURCE_ID.into()),
            name: "中华英才网".into(),
            login_url: chinahr::LOGIN_URL.into(),
            enabled_in_mvp: false,
        },
    ]
}

/// 支持返回完整 `StoredJob`（含公司规模、HR 活跃度、去重键等扩展信息）的职位源扩展接口。
#[async_trait]
pub trait StoredJobSource: JobSource {
    async fn search_stored(
        &self,
        query: &JobQuery,
        page: u32,
    ) -> Result<(Vec<StoredJob>, bool), SourceError>;

    async fn detail_stored(&self, id: &SourceJobId) -> Result<StoredJob, SourceError>;

    async fn detail_stored_with_url(
        &self,
        id: &SourceJobId,
        _url_override: Option<&str>,
    ) -> Result<StoredJob, SourceError> {
        self.detail_stored(id).await
    }
}

#[async_trait]
impl StoredJobSource for BossZhipinSource {
    async fn search_stored(
        &self,
        query: &JobQuery,
        page: u32,
    ) -> Result<(Vec<StoredJob>, bool), SourceError> {
        BossZhipinSource::search_stored(self, query, page).await
    }

    async fn detail_stored(&self, id: &SourceJobId) -> Result<StoredJob, SourceError> {
        BossZhipinSource::detail_stored(self, id).await
    }

    async fn detail_stored_with_url(
        &self,
        id: &SourceJobId,
        url_override: Option<&str>,
    ) -> Result<StoredJob, SourceError> {
        BossZhipinSource::detail_stored_with_url(self, id, url_override).await
    }
}

#[async_trait]
impl StoredJobSource for ChinaHrSource {
    async fn search_stored(
        &self,
        query: &JobQuery,
        page: u32,
    ) -> Result<(Vec<StoredJob>, bool), SourceError> {
        ChinaHrSource::search_stored(self, query, page).await
    }

    async fn detail_stored(&self, id: &SourceJobId) -> Result<StoredJob, SourceError> {
        ChinaHrSource::detail_stored(self, id).await
    }
}

struct RegisteredSource {
    job_source: Arc<dyn JobSource>,
    stored_source: Option<Arc<dyn StoredJobSource>>,
}

/// 招聘平台适配器注册表：统一管理各平台 `JobSource` 实例与按平台检索入口。
#[derive(Default)]
pub struct SourceRegistry {
    sources: BTreeMap<String, RegisteredSource>,
}

impl SourceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 使用默认节流配置注册全部内置招聘平台（每个平台拥有独立的节流器实例）。
    pub fn with_builtin(browser: Arc<dyn BrowserPort>) -> Self {
        Self::with_builtin_config(browser, ThrottleConfig::default())
    }

    /// 使用指定节流配置注册全部内置招聘平台（每个平台拥有独立的节流器实例）。
    pub fn with_builtin_config(
        browser: Arc<dyn BrowserPort>,
        throttle_config: ThrottleConfig,
    ) -> Self {
        let mut registry = Self::new();
        registry.register_stored(Arc::new(BossZhipinSource::new(
            browser.clone(),
            RequestThrottle::new(throttle_config),
        )));
        registry.register_stored(Arc::new(ChinaHrSource::new(
            browser,
            RequestThrottle::new(throttle_config),
        )));
        registry
    }

    /// 注册实现了 `StoredJobSource` 的职位源适配器。
    pub fn register_stored<S>(&mut self, source: Arc<S>)
    where
        S: StoredJobSource + 'static,
    {
        let key = source.id().0;
        let job_source: Arc<dyn JobSource> = source.clone();
        let stored_source: Arc<dyn StoredJobSource> = source;
        self.sources.insert(
            key,
            RegisteredSource {
                job_source,
                stored_source: Some(stored_source),
            },
        );
    }

    /// 注册任意 `JobSource` 实现。
    pub fn register(&mut self, source: Arc<dyn JobSource>) {
        let key = source.id().0;
        self.sources.insert(
            key,
            RegisteredSource {
                job_source: source,
                stored_source: None,
            },
        );
    }

    /// 按 `source_id` 获取对应的 `JobSource`。
    pub fn get(&self, source_id: &str) -> Option<Arc<dyn JobSource>> {
        self.sources
            .get(source_id)
            .map(|entry| entry.job_source.clone())
    }

    /// 列出已注册的所有平台标识。
    pub fn list_ids(&self) -> Vec<SourceId> {
        self.sources.keys().map(|id| SourceId(id.clone())).collect()
    }

    /// 按 `source_id` 搜索职位并返回带去重键与扩展元信息的 `StoredJob` 列表。
    pub async fn search_stored(
        &self,
        source_id: &str,
        query: &JobQuery,
        page: u32,
    ) -> Result<(Vec<StoredJob>, bool), SourceError> {
        let entry = self
            .sources
            .get(source_id)
            .ok_or_else(|| SourceError::Parse(format!("unknown job source: {source_id}")))?;

        if let Some(stored) = &entry.stored_source {
            return stored.search_stored(query, page).await;
        }

        let job_page = entry.job_source.search(query, page).await?;
        let fetched_at = now_unix_secs();
        let jobs = job_page
            .jobs
            .into_iter()
            .map(|job| wrap_job_as_stored(job, fetched_at))
            .collect();
        Ok((jobs, job_page.has_more))
    }

    /// 按 `source_id` 获取单个职位详情并返回 `StoredJob`（可传入原站完整链接以保留会话参数）。
    pub async fn detail_stored(
        &self,
        source_id: &str,
        id: &SourceJobId,
    ) -> Result<StoredJob, SourceError> {
        self.detail_stored_with_url(source_id, id, None).await
    }

    pub async fn detail_stored_with_url(
        &self,
        source_id: &str,
        id: &SourceJobId,
        url_override: Option<&str>,
    ) -> Result<StoredJob, SourceError> {
        let entry = self
            .sources
            .get(source_id)
            .ok_or_else(|| SourceError::Parse(format!("unknown job source: {source_id}")))?;

        if let Some(stored) = &entry.stored_source {
            return stored.detail_stored_with_url(id, url_override).await;
        }

        let job = entry.job_source.detail(id).await?;
        Ok(wrap_job_as_stored(job, now_unix_secs()))
    }
}

fn wrap_job_as_stored(job: Job, fetched_at: i64) -> StoredJob {
    let id = format!("{}:{}", job.source.0, job.source_job_id.0);
    let dedup_key = job_dedup_key(&job.company, &job.title, &job.city);
    StoredJob {
        id,
        job,
        company_size: None,
        financing_stage: None,
        industry: None,
        hr_name: None,
        hr_active: None,
        benefits: Vec::new(),
        dedup_key,
        fetched_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RoutingFakeBrowser;

    #[async_trait]
    impl BrowserPort for RoutingFakeBrowser {
        async fn open_login(&self, _url: &str) -> Result<(), SourceError> {
            Ok(())
        }

        async fn load_and_extract(&self, url: &str, _script: &str) -> Result<String, SourceError> {
            if url.contains("zhipin.com") {
                Ok(r#"{
                    "has_more": true,
                    "jobs": [
                        {
                            "id": "b1",
                            "title": "Rust 后端工程师",
                            "company": "示例科技",
                            "city": "北京·朝阳区",
                            "salary": "25-40K·14薪",
                            "experience": "3-5年",
                            "education": "本科",
                            "skills": ["Rust", "PostgreSQL"],
                            "hr_name": "王先生"
                        }
                    ]
                }"#
                .into())
            } else if url.contains("chinahr.com") {
                Ok(r#"{
                    "has_more": false,
                    "jobs": [
                        {
                            "id": "c1",
                            "title": "Rust 后端工程师",
                            "company": "示例科技",
                            "city": "北京-朝阳区",
                            "salary": "2.5万-4万·14薪",
                            "experience": "3-5年",
                            "education": "本科",
                            "skills": ["Rust"]
                        }
                    ]
                }"#
                .into())
            } else {
                Err(SourceError::Browser(format!("unexpected url: {url}")))
            }
        }
    }

    #[test]
    fn lists_boss_and_chinahr() {
        let sources = builtin_sources();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].id, SourceId("boss".into()));
        assert!(sources[0].enabled_in_mvp);
        assert_eq!(sources[1].id, SourceId("chinahr".into()));
    }

    #[tokio::test]
    async fn registry_gets_sources_and_produces_consistent_cross_source_dedup_key() {
        let browser = Arc::new(RoutingFakeBrowser);
        let registry = SourceRegistry::with_builtin_config(
            browser,
            ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 10,
            },
        );

        assert!(registry.get("boss").is_some());
        assert!(registry.get("chinahr").is_some());
        assert!(registry.get("unknown").is_none());
        assert_eq!(registry.list_ids().len(), 2);

        let query = JobQuery {
            keyword: "Rust".into(),
            city: Some("北京".into()),
        };

        let (boss_jobs, boss_more) = registry.search_stored("boss", &query, 1).await.unwrap();
        let (chr_jobs, chr_more) = registry.search_stored("chinahr", &query, 1).await.unwrap();

        assert!(boss_more);
        assert!(!chr_more);
        assert_eq!(boss_jobs.len(), 1);
        assert_eq!(chr_jobs.len(), 1);
        assert_eq!(boss_jobs[0].hr_name.as_deref(), Some("王先生"));
        assert_eq!(boss_jobs[0].dedup_key, chr_jobs[0].dedup_key);

        let unknown_err = registry
            .search_stored("nonexistent", &query, 1)
            .await
            .unwrap_err();
        assert!(matches!(unknown_err, SourceError::Parse(_)));
    }
}
