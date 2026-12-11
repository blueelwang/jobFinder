//! 应用组装根与门面 API（ARCHITECTURE 第 3.1、9 节）。
//!
//! 各平台壳层（Tauri 桌面 / 移动 / CLI）只与 `AppFacade` 交互，不在壳层中编写业务逻辑。

pub mod ai_service;
pub mod error;
pub mod intelligence_service;
pub mod job_service;
pub mod profile_service;

use std::path::Path;
use std::sync::Arc;

use jf_ai::{ModelOption, ProviderInfo, Registry, TestResult};
use jf_core::ai::AiConfigRecord;
use jf_core::features::{JobMark, QuizAttemptReport, QuizRecord, ScoredJob, SkillMapReport};
use jf_core::ports::{BrowserPort, InMemorySecretStore, SecretStore, SessionStatus, SourceError};
use jf_core::profile::{ResumeVersion, UserPreferences, UserProfile};
use jf_sources::{SourceDescriptor, SourceRegistry, ThrottleConfig, builtin_sources};
use jf_storage::{
    Database, SqliteAiConfigRepository, SqliteAnalysisRepository, SqliteJobRepository,
    SqliteProfileRepository, SqliteQuizRepository, SqliteSkillMapRepository,
};
use serde::{Deserialize, Serialize};

pub use ai_service::{
    AiService, FetchModelsInput, SaveConfigInput, TestConnectionInput, ValidateKeyResult,
};
pub use error::{AppErrorDetail, AppErrorPayload};
pub use intelligence_service::{
    IntelligenceService, JobAnalyzeInput, JobAnalyzeProgress, JobInsightResponse,
    QuizGenerateInput, QuizSubmitInput, ResumeReviewInput, ResumeReviewProgress,
    ResumeReviewResponse, SkillMapInput, SkillMapProgress,
};
pub use job_service::{
    JobListFilter, JobMarkInput, JobSearchInput, JobSearchResponse, JobService, ManualJobInput,
};
pub use profile_service::{
    ImportResumeFileInput, ImportResumeOutput, ImportResumeTextInput, ProfileService,
    ResumeImportProgress, UpdateResumeInput,
};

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

/// 占位 `BrowserPort`，用于测试或无浏览器壳层。
pub struct NoopBrowserPort;

#[async_trait::async_trait]
impl BrowserPort for NoopBrowserPort {
    async fn open_login(&self, _url: &str) -> Result<(), SourceError> {
        Err(SourceError::Browser("browser port unavailable".into()))
    }

    async fn load_and_extract(&self, _url: &str, _script: &str) -> Result<String, SourceError> {
        Err(SourceError::Browser("browser port unavailable".into()))
    }
}

pub struct AppFacade {
    ai: Arc<AiService>,
    profile: ProfileService,
    jobs: JobService,
    intel: IntelligenceService,
}

impl AppFacade {
    /// 使用本地 SQLite 文件、平台 `SecretStore` 与平台 `BrowserPort` 初始化（生产壳层入口）。
    pub fn init_sqlite(
        db_path: &Path,
        secrets: Arc<dyn SecretStore>,
        browser: Arc<dyn BrowserPort>,
    ) -> Result<Self, AppError> {
        let db = Arc::new(Database::open(db_path).map_err(|e| AppError::Init(e.to_string()))?);
        Self::init_with_db(db, secrets, browser, ThrottleConfig::default())
    }

    /// 内存 SQLite + 内存 `SecretStore`，用于测试与无状态预览。
    pub fn init_in_memory() -> Result<Self, AppError> {
        let db = Arc::new(Database::open_in_memory().map_err(|e| AppError::Init(e.to_string()))?);
        let secrets = Arc::new(InMemorySecretStore::new());
        let browser: Arc<dyn BrowserPort> = Arc::new(NoopBrowserPort);
        Self::init_with_db(
            db,
            secrets,
            browser,
            ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 100,
            },
        )
    }

    pub fn init_with_db(
        db: Arc<Database>,
        secrets: Arc<dyn SecretStore>,
        browser: Arc<dyn BrowserPort>,
        throttle_config: ThrottleConfig,
    ) -> Result<Self, AppError> {
        let ai_registry = Registry::builtin().map_err(|e| AppError::Init(e.to_string()))?;

        let ai_repo = Arc::new(SqliteAiConfigRepository::new(db.clone()));
        let profile_repo = Arc::new(SqliteProfileRepository::new(db.clone()));
        let job_repo = Arc::new(SqliteJobRepository::new(db.clone()));
        let analysis_repo = Arc::new(SqliteAnalysisRepository::new(db.clone()));
        let skill_map_repo = Arc::new(SqliteSkillMapRepository::new(db.clone()));
        let quiz_repo = Arc::new(SqliteQuizRepository::new(db));

        let ai = Arc::new(AiService::new(ai_registry, ai_repo, secrets));
        let profile = ProfileService::new(profile_repo.clone(), ai.clone());
        let sources = SourceRegistry::with_builtin_config(browser.clone(), throttle_config);
        let jobs = JobService::new(sources, browser, job_repo.clone(), profile_repo.clone());
        let intel = IntelligenceService::new(
            ai.clone(),
            profile_repo,
            job_repo,
            analysis_repo,
            skill_map_repo,
            quiz_repo,
        );

        Ok(Self {
            ai,
            profile,
            jobs,
            intel,
        })
    }

    pub fn app_info(&self) -> AppInfo {
        AppInfo {
            name: "JobFinder".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            providers: self.ai.list_providers(),
            sources: builtin_sources(),
        }
    }

    // ---------- ai-gateway ----------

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

    // ---------- profile ----------

    pub fn profile_get(&self) -> Result<UserProfile, AppErrorPayload> {
        self.profile.get_profile()
    }

    pub fn prefs_set(&self, prefs: UserPreferences) -> Result<UserProfile, AppErrorPayload> {
        self.profile.save_preferences(prefs)
    }

    pub async fn profile_import_resume_file(
        &self,
        input: ImportResumeFileInput,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        self.profile.import_resume_file(input).await
    }

    pub async fn profile_import_resume_file_with_progress(
        &self,
        input: ImportResumeFileInput,
        on_progress: impl Fn(ResumeImportProgress) + Send + Sync,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        self.profile
            .import_resume_file_with_progress(input, on_progress)
            .await
    }

    pub async fn profile_import_resume_text(
        &self,
        input: ImportResumeTextInput,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        self.profile.import_resume_text(input).await
    }

    pub async fn profile_import_resume_text_with_progress(
        &self,
        input: ImportResumeTextInput,
        on_progress: impl Fn(ResumeImportProgress) + Send + Sync,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        self.profile
            .import_resume_text_with_progress(input, on_progress)
            .await
    }

    pub fn profile_update_resume(
        &self,
        input: UpdateResumeInput,
    ) -> Result<ResumeVersion, AppErrorPayload> {
        self.profile.update_resume(input)
    }

    // ---------- job-source & job-list ----------

    pub fn source_list(&self) -> Vec<SourceDescriptor> {
        self.jobs.list_sources()
    }

    pub async fn source_login(&self, source_id: &str) -> Result<(), AppErrorPayload> {
        self.jobs.open_login(source_id).await
    }

    pub async fn source_session(&self, source_id: &str) -> Result<SessionStatus, AppErrorPayload> {
        self.jobs.check_session(source_id).await
    }

    pub async fn jobs_search(
        &self,
        input: JobSearchInput,
    ) -> Result<JobSearchResponse, AppErrorPayload> {
        self.jobs.search_remote(input).await
    }

    pub fn jobs_list_cached(
        &self,
        filter: JobListFilter,
    ) -> Result<Vec<ScoredJob>, AppErrorPayload> {
        self.jobs.list_cached(filter)
    }

    pub fn jobs_import_manual(&self, input: ManualJobInput) -> Result<ScoredJob, AppErrorPayload> {
        self.jobs.import_manual(input)
    }

    pub async fn job_detail(
        &self,
        job_id: &str,
        refresh_remote: bool,
    ) -> Result<ScoredJob, AppErrorPayload> {
        self.jobs.get_detail(job_id, refresh_remote).await
    }

    pub fn job_mark(&self, input: JobMarkInput) -> Result<Vec<JobMark>, AppErrorPayload> {
        self.jobs.set_mark(input)
    }

    pub async fn job_open_in_platform(&self, job_id: &str) -> Result<(), AppErrorPayload> {
        self.jobs.open_job_page(job_id).await
    }

    // ---------- resume-review & job-insight ----------

    pub async fn resume_review(
        &self,
        input: ResumeReviewInput,
    ) -> Result<ResumeReviewResponse, AppErrorPayload> {
        self.intel.review_resume(input).await
    }

    pub async fn resume_review_with_progress(
        &self,
        input: ResumeReviewInput,
        on_progress: impl Fn(ResumeReviewProgress) + Send + Sync,
    ) -> Result<ResumeReviewResponse, AppErrorPayload> {
        self.intel
            .review_resume_with_progress(input, on_progress)
            .await
    }

    pub fn resume_review_history(&self) -> Result<Vec<ResumeReviewResponse>, AppErrorPayload> {
        self.intel.list_resume_reviews()
    }

    pub async fn job_analyze(
        &self,
        input: JobAnalyzeInput,
    ) -> Result<JobInsightResponse, AppErrorPayload> {
        self.intel.analyze_job(input).await
    }

    pub async fn job_analyze_with_progress(
        &self,
        input: JobAnalyzeInput,
        on_progress: impl Fn(JobAnalyzeProgress) + Send + Sync,
    ) -> Result<JobInsightResponse, AppErrorPayload> {
        self.intel
            .analyze_job_with_progress(input, on_progress)
            .await
    }

    pub fn job_insight_latest(
        &self,
        job_id: &str,
    ) -> Result<Option<JobInsightResponse>, AppErrorPayload> {
        self.intel.latest_job_insight(job_id)
    }

    // ---------- skill-map ----------

    pub async fn skill_map_generate(
        &self,
        input: SkillMapInput,
    ) -> Result<SkillMapReport, AppErrorPayload> {
        self.intel.generate_skill_map(input).await
    }

    pub async fn skill_map_generate_with_progress(
        &self,
        input: SkillMapInput,
        on_progress: impl Fn(SkillMapProgress) + Send + Sync,
    ) -> Result<SkillMapReport, AppErrorPayload> {
        self.intel
            .generate_skill_map_with_progress(input, on_progress)
            .await
    }

    pub fn skill_map_list(&self) -> Result<Vec<SkillMapReport>, AppErrorPayload> {
        self.intel.list_skill_maps()
    }

    // ---------- skill-quiz ----------

    pub async fn quiz_generate(
        &self,
        input: QuizGenerateInput,
    ) -> Result<QuizRecord, AppErrorPayload> {
        self.intel.generate_quiz(input).await
    }

    pub fn quiz_list(&self) -> Result<Vec<QuizRecord>, AppErrorPayload> {
        self.intel.list_quizzes()
    }

    pub async fn quiz_submit(
        &self,
        input: QuizSubmitInput,
    ) -> Result<QuizAttemptReport, AppErrorPayload> {
        self.intel.submit_quiz(input).await
    }

    pub fn quiz_attempts(
        &self,
        quiz_id: Option<&str>,
    ) -> Result<Vec<QuizAttemptReport>, AppErrorPayload> {
        self.intel.list_quiz_attempts(quiz_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jf_core::ai::{ConfigStatus, secret_key_name};
    use jf_core::features::{JobMarkKind, UserAnswer};
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct FakeBrowser {
        payload: String,
    }

    #[async_trait::async_trait]
    impl BrowserPort for FakeBrowser {
        async fn open_login(&self, _url: &str) -> Result<(), SourceError> {
            Ok(())
        }

        async fn load_and_extract(&self, _url: &str, _script: &str) -> Result<String, SourceError> {
            Ok(self.payload.clone())
        }
    }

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
        let secrets = Arc::new(InMemorySecretStore::new());
        let app = AppFacade::init_with_db(
            db,
            secrets.clone(),
            Arc::new(NoopBrowserPort),
            ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 100,
            },
        )
        .unwrap();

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

        let models = app
            .ai_fetch_models(FetchModelsInput {
                provider_id: "deepseek".into(),
                api_key: Some(secret_key.into()),
                config_id: None,
                custom_base_url: Some(server.uri()),
                custom_protocol: None,
            })
            .await
            .unwrap();
        // 仅返回远端真实返回的 2 个模型（不混入未在远端返回的内置型号）
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "deepseek-chat");
        assert!(models[0].recommended);
        assert_eq!(models[1].id, "deepseek-new-preview");

        let saved = app
            .ai_save_config(SaveConfigInput {
                id: None,
                provider_id: "deepseek".into(),
                display_name: None,
                model_id: "deepseek-chat".into(),
                api_key: Some(secret_key.into()),
                set_default: None,
                custom_base_url: Some(server.uri()),
                custom_protocol: None,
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

        let after_del = app.ai_delete_config(&saved.id).unwrap();
        assert!(after_del.is_empty());
        assert_eq!(secrets.get(&secret_key_name(&saved.id)).unwrap(), None);
    }

    #[tokio::test]
    async fn end_to_end_profile_jobs_review_insight_skillmap_and_quiz() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let secrets = Arc::new(InMemorySecretStore::new());
        let fake_browser = Arc::new(FakeBrowser {
            payload: serde_json::json!({
                "jobs": [
                    {
                        "id": "boss-rust-1",
                        "title": "Rust 后端工程师",
                        "company": "星辰科技",
                        "city": "杭州",
                        "district": "西湖区",
                        "salary": "30-45K·14薪",
                        "experience": "3-5年",
                        "education": "本科",
                        "skills": ["Rust", "Tokio", "PostgreSQL"],
                        "description": "负责高并发 Rust 后端服务设计与开发",
                        "company_size": "500-999人",
                        "hr_active": "刚刚活跃"
                    },
                    {
                        "id": "boss-sales-1",
                        "title": "大客户销售",
                        "company": "星辰科技",
                        "city": "杭州",
                        "salary": "10-20K",
                        "skills": [],
                        "description": "负责商务拓展"
                    }
                ],
                "has_more": false
            })
            .to_string(),
        });
        let app = AppFacade::init_with_db(
            db,
            secrets,
            fake_browser,
            ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 100,
            },
        )
        .unwrap();

        let server = MockServer::start().await;
        app.ai_save_config(SaveConfigInput {
            id: None,
            provider_id: "deepseek".into(),
            display_name: None,
            model_id: "deepseek-chat".into(),
            api_key: Some("sk-e2e-test-1234567890".into()),
            set_default: Some(true),
            custom_base_url: Some(server.uri()),
            custom_protocol: None,
            tested_ok: Some(true),
        })
        .unwrap();

        // 1. 简历导入（脱敏 + AI 解析）
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "model": "deepseek-chat",
                "choices": [{
                    "message": {
                        "content": serde_json::json!({
                            "name": null,
                            "summary": "5年 Rust 后端开发",
                            "years_of_experience": 5,
                            "education": "Bachelor",
                            "target_titles": ["Rust 后端工程师"],
                            "skills": ["Rust", "Tokio", "PostgreSQL"],
                            "work_experiences": [],
                            "projects": [],
                            "educations": []
                        }).to_string()
                    },
                    "finish_reason": "stop"
                }]
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        let imported = app
            .profile_import_resume_text(ImportResumeTextInput {
                raw_text: "姓名：张三\n手机：13812345678\n邮箱：zhangsan@example.com\n5年 Rust/Tokio/PostgreSQL 经验".into(),
                format: None,
                file_name: Some("cv.md".into()),
                parse_with_ai: true,
                redact_pii: Some(true),
            })
            .await
            .unwrap();
        assert!(imported.ai_parsed);
        assert_eq!(imported.redacted_counts.phones, 1);
        assert_eq!(imported.redacted_counts.emails, 1);
        assert_eq!(imported.resume.structured.years_of_experience, 5);

        // 2. 设置求职偏好 + 搜索 BOSS 直聘职位（应自动过滤掉“大客户销售”）
        app.prefs_set(UserPreferences {
            keywords: vec!["Rust".into()],
            cities: vec!["杭州".into()],
            salary_min: Some(25_000),
            salary_max: Some(45_000),
            ..Default::default()
        })
        .unwrap();

        let search_res = app
            .jobs_search(JobSearchInput {
                source_id: "boss".into(),
                keyword: "Rust".into(),
                city: Some("杭州".into()),
                page: 1,
            })
            .await
            .unwrap();
        assert_eq!(search_res.jobs.len(), 1);
        let job_id = search_res.jobs[0].stored.id.clone();
        assert!(search_res.jobs[0].score.as_ref().unwrap().total >= 85);

        // 收藏职位
        app.job_mark(JobMarkInput {
            job_id: job_id.clone(),
            kind: Some(JobMarkKind::Favorite),
            reason: None,
        })
        .unwrap();

        // 3. 简历诊断 + 缓存命中
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "model": "deepseek-chat",
                "choices": [{
                    "message": {
                        "content": serde_json::json!({
                            "overall_score": 82,
                            "target_role": "Rust 后端工程师",
                            "role_match_score": 88,
                            "summary": "技术栈契合度高，建议补充高并发压测指标",
                            "dimensions": [{ "dimension": "成果量化", "score": 70, "comment": "可加强" }],
                            "strengths": ["Rust 实战丰富"],
                            "suggestions": [{
                                "section": "项目经历",
                                "issue": "缺少量化指标",
                                "original": "优化服务性能",
                                "suggested": "将 P99 延迟从 300ms 降至 60ms",
                                "priority": "high"
                            }]
                        }).to_string()
                    },
                    "finish_reason": "stop"
                }]
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        let review1 = app
            .resume_review(ResumeReviewInput {
                target_role: Some("Rust 后端工程师".into()),
                job_id: None,
                force_refresh: false,
            })
            .await
            .unwrap();
        assert!(!review1.cached);
        assert_eq!(review1.result.overall_score, 82);

        let review2 = app
            .resume_review(ResumeReviewInput {
                target_role: Some("Rust 后端工程师".into()),
                job_id: None,
                force_refresh: false,
            })
            .await
            .unwrap();
        assert!(review2.cached);

        // 4. 职位详情 AI 匹配分析
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "model": "deepseek-chat",
                "choices": [{
                    "message": {
                        "content": serde_json::json!({
                            "overall_score": 90,
                            "verdict": "strongly_recommend",
                            "verdict_summary": "核心技术栈完全匹配",
                            "matched_requirements": [{ "requirement": "Rust 后端", "resume_evidence": "5年 Rust 经验" }],
                            "missing_skills": [{ "skill": "Kubernetes", "importance": "bonus", "jd_evidence": "云原生加分", "suggestion": "补充容器编排实践" }],
                            "company_attractiveness": {
                                "summary": "成长期技术团队",
                                "highlights": ["HR 活跃"],
                                "risks": [],
                                "salary_competitiveness": "高于杭州同级中位数",
                                "disclaimer": "以上包含 AI 推断，仅供参考"
                            },
                            "career_outlook": "Rust 在基础设施方向需求稳定增长",
                            "action_suggestions": ["重点准备 Tokio 并发问题"],
                            "greeting_draft": "您好，我有 5 年 Rust 高并发服务开发经验..."
                        }).to_string()
                    },
                    "finish_reason": "stop"
                }]
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        let insight = app
            .job_analyze(JobAnalyzeInput {
                job_id: job_id.clone(),
                force_refresh: false,
            })
            .await
            .unwrap();
        assert_eq!(insight.result.overall_score, 90);
        assert_eq!(insight.result.verdict, "strongly_recommend");

        // 5. 能力标签汇总
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "model": "deepseek-chat",
                "choices": [{
                    "message": {
                        "content": serde_json::json!({
                            "summary": "Rust 后端岗位重点考察异步运行时与数据库性能调优",
                            "tags": [{
                                "name": "Rust",
                                "category": "language",
                                "frequency_percent": 100,
                                "required_percent": 100,
                                "aliases": [],
                                "source_job_titles": ["Rust 后端工程师"],
                                "user_has": true
                            }],
                            "filtered_out": [{
                                "requirement": "35岁以下",
                                "reason_type": "discriminatory",
                                "explanation": "涉嫌年龄歧视"
                            }]
                        }).to_string()
                    },
                    "finish_reason": "stop"
                }]
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        let skill_map = app
            .skill_map_generate(SkillMapInput {
                keyword: "Rust".into(),
                city: Some("杭州".into()),
                extra_jds: vec![],
            })
            .await
            .unwrap();
        assert_eq!(skill_map.sample_count, 1);
        assert_eq!(skill_map.tags[0].name, "Rust");
        assert_eq!(skill_map.filtered_out.len(), 1);

        // 6. 能力测验生成与判分
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "model": "deepseek-chat",
                "choices": [{
                    "message": {
                        "content": serde_json::json!({
                            "title": "Rust 核心能力测验",
                            "questions": [
                                {
                                    "id": "q1",
                                    "skill": "Rust",
                                    "difficulty": "senior",
                                    "kind": "single_choice",
                                    "prompt": "哪个智能指针支持多线程共享所有权？",
                                    "options": ["A. Rc", "B. Arc", "C. Box", "D. RefCell"],
                                    "correct_answers": ["B"],
                                    "reference_explanation": "Arc 使用原子引用计数，实现 Send + Sync。"
                                },
                                {
                                    "id": "q2",
                                    "skill": "Tokio",
                                    "difficulty": "senior",
                                    "kind": "short_answer",
                                    "prompt": "简述 Tokio 中不要在 async 函数里直接调用阻塞 IO 的原因。",
                                    "options": [],
                                    "correct_answers": ["会阻塞 worker 线程", "使用 spawn_blocking"],
                                    "reference_explanation": "应使用 tokio::task::spawn_blocking 隔离阻塞操作。"
                                }
                            ]
                        }).to_string()
                    },
                    "finish_reason": "stop"
                }]
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        let quiz = app
            .quiz_generate(QuizGenerateInput {
                skills: vec![],
                difficulty: None,
                question_count: Some(5),
            })
            .await
            .unwrap();
        assert_eq!(quiz.questions.len(), 2);

        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "model": "deepseek-chat",
                "choices": [{
                    "message": {
                        "content": serde_json::json!({
                            "short_answer_grades": [{
                                "question_id": "q2",
                                "score": 80,
                                "feedback": "答出了阻塞 worker 线程的核心原因，可补充 spawn_blocking"
                            }],
                            "skill_mastery": [
                                { "skill": "Rust", "mastery_percent": 100, "gap_note": "基础扎实" },
                                { "skill": "Tokio", "mastery_percent": 80, "gap_note": "工程细节可继续打磨" }
                            ],
                            "summary": "整体表现优秀",
                            "improvement_plan": [{
                                "priority": "medium",
                                "topic": "Tokio 调度器与阻塞隔离",
                                "learning_path": "阅读 Tokio 调度器源码与官方文档",
                                "resource_types": ["官方文档"],
                                "estimated_hours": 4
                            }]
                        }).to_string()
                    },
                    "finish_reason": "stop"
                }]
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        let attempt = app
            .quiz_submit(QuizSubmitInput {
                quiz_id: quiz.id.clone(),
                answers: vec![
                    UserAnswer {
                        question_id: "q1".into(),
                        selected: vec!["B".into()],
                        text_answer: None,
                        reported_invalid: false,
                    },
                    UserAnswer {
                        question_id: "q2".into(),
                        selected: vec![],
                        text_answer: Some("会占满 Tokio worker 线程池导致饥饿".into()),
                        reported_invalid: false,
                    },
                ],
            })
            .await
            .unwrap();
        assert_eq!(attempt.total_score, 90); // (100 + 80) / 2
        assert_eq!(attempt.improvement_plan.len(), 1);
    }

    #[tokio::test]
    async fn custom_relay_requires_base_url_and_supports_protocol_override() {
        let app = AppFacade::init_in_memory().unwrap();

        // 未填 Base URL 应拒绝
        let missing_url = app.ai_save_config(SaveConfigInput {
            id: None,
            provider_id: "custom_relay".into(),
            display_name: None,
            model_id: "claude-sonnet-4".into(),
            api_key: Some("sk-relay-1234567890".into()),
            set_default: Some(true),
            custom_base_url: None,
            custom_protocol: Some(jf_ai::Protocol::Anthropic),
            tested_ok: None,
        });
        assert!(missing_url.is_err());

        // 通过 Anthropic 协议连接中转站
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .and(header("x-api-key", "sk-relay-1234567890"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [
                    { "id": "claude-opus-4-6", "display_name": "Claude Opus 4.6" },
                    { "id": "claude-sonnet-4-6", "display_name": "Claude Sonnet 4.6" }
                ]
            })))
            .mount(&server)
            .await;

        let models = app
            .ai_fetch_models(FetchModelsInput {
                provider_id: "custom_relay".into(),
                api_key: Some("sk-relay-1234567890".into()),
                config_id: None,
                custom_base_url: Some(server.uri()),
                custom_protocol: Some(jf_ai::Protocol::Anthropic),
            })
            .await
            .unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "claude-opus-4-6");

        let saved = app
            .ai_save_config(SaveConfigInput {
                id: None,
                provider_id: "custom_relay".into(),
                display_name: None,
                model_id: "claude-sonnet-4-6".into(),
                api_key: Some("sk-relay-1234567890".into()),
                set_default: Some(true),
                custom_base_url: Some(server.uri()),
                custom_protocol: Some(jf_ai::Protocol::Anthropic),
                tested_ok: Some(true),
            })
            .unwrap();
        assert_eq!(saved.custom_protocol.as_deref(), Some("anthropic"));
        assert!(saved.display_name.contains("中转站"));
    }

    #[tokio::test]
    async fn resume_import_emits_ordered_progress_stages() {
        let app = AppFacade::init_in_memory().unwrap();
        let events = std::sync::Mutex::new(Vec::<ResumeImportProgress>::new());

        let out = app
            .profile_import_resume_text_with_progress(
                ImportResumeTextInput {
                    raw_text: "姓名：张三\n手机：13800138000\n技能：Rust, Go, Kubernetes".into(),
                    format: Some(jf_core::profile::ResumeFormat::PlainText),
                    file_name: None,
                    parse_with_ai: false,
                    redact_pii: Some(true),
                },
                |p| {
                    events.lock().unwrap().push(p);
                },
            )
            .await
            .unwrap();

        assert!(!out.ai_parsed);
        let captured = events.into_inner().unwrap();
        let stages: Vec<&str> = captured.iter().map(|e| e.stage.as_str()).collect();
        assert_eq!(stages, vec!["redacting", "saving", "done"]);
        assert!(captured.windows(2).all(|w| w[0].percent <= w[1].percent));
        assert_eq!(captured.last().unwrap().percent, 100);
    }

    #[tokio::test]
    async fn resume_import_does_not_misreport_secret_store_error_as_unconfigured() {
        struct FailingReadSecrets;
        impl SecretStore for FailingReadSecrets {
            fn get(&self, _key: &str) -> Result<Option<String>, jf_core::ports::SecretError> {
                Err(jf_core::ports::SecretError(
                    "keyring read failed: User interaction is not allowed".into(),
                ))
            }

            fn set(&self, _key: &str, _value: &str) -> Result<(), jf_core::ports::SecretError> {
                Ok(())
            }

            fn delete(&self, _key: &str) -> Result<(), jf_core::ports::SecretError> {
                Ok(())
            }
        }

        let db = Arc::new(Database::open_in_memory().unwrap());
        let app = AppFacade::init_with_db(
            db,
            Arc::new(FailingReadSecrets),
            Arc::new(NoopBrowserPort),
            ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 100,
            },
        )
        .unwrap();

        app.ai_save_config(SaveConfigInput {
            id: None,
            provider_id: "deepseek".into(),
            display_name: None,
            model_id: "deepseek-chat".into(),
            api_key: Some("sk-deepseek-test-1234567890".into()),
            set_default: Some(true),
            custom_base_url: None,
            custom_protocol: None,
            tested_ok: Some(true),
        })
        .unwrap();

        let out = app
            .profile_import_resume_text(ImportResumeTextInput {
                raw_text: "7 年爬虫与后端开发经验，精通 Python / Go".into(),
                format: Some(jf_core::profile::ResumeFormat::PlainText),
                file_name: None,
                parse_with_ai: true,
                redact_pii: Some(true),
            })
            .await
            .unwrap();

        assert!(!out.ai_parsed);
        assert_eq!(out.resume.structured.years_of_experience, 7);
        assert!(out.resume.structured.skills.iter().any(|s| s == "Python"));
        let warn = out.warning.expect("must return warning");
        assert!(
            !warn.contains("尚未配置 AI 模型"),
            "unexpected misleading warning: {warn}"
        );
        assert!(
            warn.contains("无法读取已配置的模型 API Key"),
            "expected key read error guidance, got: {warn}"
        );
    }

    #[test]
    fn structured_resume_deserializes_tolerant_llm_json() {
        let messy_json = r#"{
            "name": null,
            "summary": "资深爬虫与反爬逆向工程师",
            "years_of_experience": "10年以上",
            "education": "本科",
            "target_titles": ["爬虫工程师"],
            "skills": ["Python", "Scrapy", "JS逆向"],
            "work_experiences": [
                {
                    "company": "某科技公司",
                    "title": "高级爬虫工程师",
                    "period": null,
                    "highlights": null
                }
            ],
            "projects": null,
            "educations": [
                {
                    "school": "某大学",
                    "major": null,
                    "degree": "bachelor",
                    "period": null
                }
            ]
        }"#;

        let parsed: jf_core::profile::StructuredResume =
            serde_json::from_str(messy_json).expect("must parse messy LLM JSON");
        assert_eq!(parsed.years_of_experience, 10);
        assert_eq!(parsed.education, Some(jf_core::domain::Education::Bachelor));
        assert_eq!(parsed.work_experiences.len(), 1);
        assert_eq!(parsed.work_experiences[0].period, "");
        assert!(parsed.projects.is_empty());
        assert_eq!(
            parsed.educations[0].degree,
            jf_core::domain::Education::Bachelor
        );
    }

    #[test]
    fn feature_payloads_deserialize_tolerant_llm_json() {
        let skill_json = r#"{
            "name": "Rust",
            "category": "language",
            "frequency_percent": 66.7,
            "required_percent": "50%",
            "aliases": null,
            "source_job_titles": null,
            "user_has": "true"
        }"#;
        let tag: jf_core::features::SkillTagItem =
            serde_json::from_str(skill_json).expect("tolerant skill tag");
        assert_eq!(tag.frequency_percent, 67);
        assert_eq!(tag.required_percent, 50);
        assert!(tag.user_has);
        assert!(tag.aliases.is_empty());

        let review_json = r#"{
            "overall_score": 82.4,
            "target_role": null,
            "role_match_score": "88%",
            "summary": "整体不错",
            "dimensions": [{"dimension": "内容完整度", "score": 0.85, "comment": null}],
            "strengths": null,
            "suggestions": [{"section": "项目", "issue": "缺指标", "original": null, "suggested": "补充指标", "priority": "high"}]
        }"#;
        let review: jf_core::features::ResumeReviewResult =
            serde_json::from_str(review_json).expect("tolerant resume review");
        assert_eq!(review.overall_score, 82);
        assert_eq!(review.role_match_score, 88);
        assert_eq!(review.dimensions[0].score, 85);
        assert_eq!(review.suggestions[0].original, "");

        let insight_json = r#"{
            "overall_score": "79.5",
            "verdict": "worth_trying",
            "verdict_summary": "值得尝试",
            "matched_requirements": null,
            "missing_skills": null,
            "company_attractiveness": {"summary": "稳定", "highlights": null, "risks": null, "salary_competitiveness": null, "disclaimer": null},
            "career_outlook": null,
            "action_suggestions": null,
            "greeting_draft": null
        }"#;
        let insight: jf_core::features::JobInsightResult =
            serde_json::from_str(insight_json).expect("tolerant job insight");
        assert_eq!(insight.overall_score, 80);
        assert_eq!(insight.verdict, "worth_trying");
    }
}
