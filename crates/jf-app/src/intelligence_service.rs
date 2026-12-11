//! 简历诊断（`resume-review`）、职位匹配度分析（`job-insight`）、
//! 能力标签（`skill-map`）与能力测验（`skill-quiz`）编排服务（PRD 4.3 ~ 4.6）。

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jf_ai::prompts::{
    JOB_INSIGHT_SYSTEM, JOB_INSIGHT_VERSION, RESUME_REVIEW_SYSTEM, RESUME_REVIEW_VERSION,
    SKILL_MAP_SYSTEM, SKILL_MAP_VERSION, SKILL_QUIZ_GENERATE_SYSTEM, SKILL_QUIZ_GENERATE_VERSION,
    SKILL_QUIZ_GRADE_SYSTEM, SKILL_QUIZ_GRADE_VERSION,
};
use jf_ai::{ChatMessage, ChatRequest, chat_json};
use jf_core::features::{
    AnalysisRecord, AnalysisRepository, FilteredRequirement, GradedQuestion, ImprovementStep,
    JobInsightResult, JobRepository, QuestionType, QuizAttemptReport, QuizQuestion, QuizRecord,
    QuizRepository, ResumeReviewResult, SkillMapReport, SkillMapRepository, SkillMastery,
    SkillTagItem, UserAnswer, de_null_default, de_percent_u8, grade_objective_question,
};
use jf_core::profile::ProfileRepository;
use jf_resume::redact_pii;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ai_service::AiService;
use crate::error::AppErrorPayload;

// ---------- DTOs ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeReviewInput {
    pub target_role: Option<String>,
    pub job_id: Option<String>,
    #[serde(default)]
    pub force_refresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeReviewResponse {
    pub record_id: String,
    pub result: ResumeReviewResult,
    pub cached: bool,
    pub model_id: String,
    pub created_at: i64,
}

const RESUME_REVIEW_TIMEOUT: Duration = Duration::from_secs(75);
const JOB_ANALYZE_TIMEOUT: Duration = Duration::from_secs(75);
const SKILL_MAP_TIMEOUT: Duration = Duration::from_secs(75);

/// 实时推送给前端的岗位能力画像生成进度。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillMapProgress {
    /// `"preparing"` | `"sampling"` | `"calling_ai"` | `"saving"` | `"done"` | `"error"`
    pub stage: String,
    pub percent: u8,
    pub message: String,
}

impl SkillMapProgress {
    pub fn new(stage: impl Into<String>, percent: u8, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            percent: percent.min(100),
            message: message.into(),
        }
    }
}

/// 实时推送给前端的 AI 简历诊断进度。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeReviewProgress {
    /// `"preparing"` | `"checking_cache"` | `"calling_ai"` | `"saving"` | `"done"` | `"error"`
    pub stage: String,
    pub percent: u8,
    pub message: String,
}

impl ResumeReviewProgress {
    pub fn new(stage: impl Into<String>, percent: u8, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            percent: percent.min(100),
            message: message.into(),
        }
    }
}

/// 实时推送给前端的职位 AI 匹配度分析进度。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobAnalyzeProgress {
    pub job_id: String,
    /// `"preparing"` | `"checking_cache"` | `"calling_ai"` | `"saving"` | `"done"` | `"error"`
    pub stage: String,
    pub percent: u8,
    pub message: String,
}

impl JobAnalyzeProgress {
    pub fn new(
        job_id: impl Into<String>,
        stage: impl Into<String>,
        percent: u8,
        message: impl Into<String>,
    ) -> Self {
        Self {
            job_id: job_id.into(),
            stage: stage.into(),
            percent: percent.min(100),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobAnalyzeInput {
    pub job_id: String,
    #[serde(default)]
    pub force_refresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobInsightResponse {
    pub record_id: String,
    pub job_id: String,
    pub result: JobInsightResult,
    pub cached: bool,
    pub model_id: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillMapInput {
    pub keyword: String,
    pub city: Option<String>,
    /// 用户可额外粘贴多份 JD 原文补充样本
    #[serde(default)]
    pub extra_jds: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizGenerateInput {
    #[serde(default)]
    pub skills: Vec<String>,
    /// `"junior"` | `"mid"` | `"senior"`
    pub difficulty: Option<String>,
    pub question_count: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuizSubmitInput {
    pub quiz_id: String,
    pub answers: Vec<UserAnswer>,
}

#[derive(Deserialize)]
struct SkillMapAiPayload {
    #[serde(default, deserialize_with = "de_null_default")]
    summary: String,
    #[serde(default, deserialize_with = "de_null_default")]
    tags: Vec<SkillTagItem>,
    #[serde(default, deserialize_with = "de_null_default")]
    filtered_out: Vec<FilteredRequirement>,
}

#[derive(Deserialize)]
struct QuizGenerateAiPayload {
    #[serde(default, deserialize_with = "de_null_default")]
    title: String,
    #[serde(default, deserialize_with = "de_null_default")]
    questions: Vec<QuizQuestion>,
}

#[derive(Deserialize)]
struct ShortAnswerGradeItem {
    #[serde(default, deserialize_with = "de_null_default")]
    question_id: String,
    #[serde(default, deserialize_with = "de_percent_u8")]
    score: u8,
    #[serde(default, deserialize_with = "de_null_default")]
    feedback: String,
}

#[derive(Deserialize)]
struct QuizGradeAiPayload {
    #[serde(default, deserialize_with = "de_null_default")]
    short_answer_grades: Vec<ShortAnswerGradeItem>,
    #[serde(default, deserialize_with = "de_null_default")]
    skill_mastery: Vec<SkillMastery>,
    #[serde(default, deserialize_with = "de_null_default")]
    summary: String,
    #[serde(default, deserialize_with = "de_null_default")]
    improvement_plan: Vec<ImprovementStep>,
}

pub struct IntelligenceService {
    ai: Arc<AiService>,
    profile_repo: Arc<dyn ProfileRepository>,
    job_repo: Arc<dyn JobRepository>,
    analysis_repo: Arc<dyn AnalysisRepository>,
    skill_map_repo: Arc<dyn SkillMapRepository>,
    quiz_repo: Arc<dyn QuizRepository>,
}

impl IntelligenceService {
    pub fn new(
        ai: Arc<AiService>,
        profile_repo: Arc<dyn ProfileRepository>,
        job_repo: Arc<dyn JobRepository>,
        analysis_repo: Arc<dyn AnalysisRepository>,
        skill_map_repo: Arc<dyn SkillMapRepository>,
        quiz_repo: Arc<dyn QuizRepository>,
    ) -> Self {
        Self {
            ai,
            profile_repo,
            job_repo,
            analysis_repo,
            skill_map_repo,
            quiz_repo,
        }
    }

    // ---------- 简历分析（PRD 4.4） ----------

    pub async fn review_resume(
        &self,
        input: ResumeReviewInput,
    ) -> Result<ResumeReviewResponse, AppErrorPayload> {
        self.review_resume_with_progress(input, |_| {}).await
    }

    pub async fn review_resume_with_progress(
        &self,
        input: ResumeReviewInput,
        on_progress: impl Fn(ResumeReviewProgress) + Send + Sync,
    ) -> Result<ResumeReviewResponse, AppErrorPayload> {
        on_progress(ResumeReviewProgress::new(
            "preparing",
            15,
            "正在加载本地简历并执行敏感信息脱敏...",
        ));

        let profile = self.profile_repo.get_default()?;
        let resume = profile.current_resume.ok_or_else(|| {
            AppErrorPayload::new("profile.no_resume", "请先在「简历档案」导入你的简历")
        })?;

        let target_job = match input.job_id.as_deref() {
            Some(jid) => self.job_repo.get(jid)?,
            None => None,
        };

        let target_role = input
            .target_role
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| target_job.as_ref().map(|j| j.job.title.clone()))
            .or_else(|| profile.preferences.keywords.first().cloned())
            .or_else(|| resume.structured.target_titles.first().cloned())
            .unwrap_or_else(|| "软件研发工程师".into());

        let (provider, model_id, provider_info) = self.ai.resolve_default_provider()?;
        let resume_text = prepare_resume_for_ai(
            &resume.raw_text,
            resume.redact_pii,
            resume.structured.name.as_deref(),
        );
        let job_context = target_job
            .as_ref()
            .map(|j| {
                format!(
                    "\n\n目标具体职位：{} @ {}\nJD：\n{}",
                    j.job.title, j.job.company, j.job.description
                )
            })
            .unwrap_or_default();

        let input_hash = stable_hash(&[
            "resume_review",
            RESUME_REVIEW_VERSION,
            &model_id,
            &target_role,
            &resume_text,
            &job_context,
        ]);

        on_progress(ResumeReviewProgress::new(
            "checking_cache",
            30,
            if input.force_refresh {
                "已开启强制重新分析，准备请求 AI 模型..."
            } else {
                "正在检查是否已有同简历同目标岗位的本地缓存..."
            },
        ));

        if !input.force_refresh
            && let Some(cached) = self
                .analysis_repo
                .find_by_hash("resume_review", &input_hash)?
            && let Ok(parsed) = serde_json::from_str::<ResumeReviewResult>(&cached.result_json)
        {
            on_progress(ResumeReviewProgress::new(
                "done",
                100,
                "已命中本地缓存报告！",
            ));
            return Ok(ResumeReviewResponse {
                record_id: cached.id,
                result: parsed,
                cached: true,
                model_id: cached.model_id,
                created_at: cached.created_at,
            });
        }

        on_progress(ResumeReviewProgress::new(
            "calling_ai",
            50,
            format!(
                "正在调用 AI 模型（{model_id}）从 5 个维度深度诊断简历（通常需 10~30 秒，最长等待 {} 秒）...",
                RESUME_REVIEW_TIMEOUT.as_secs()
            ),
        ));

        let req = ChatRequest {
            model: model_id.clone(),
            messages: vec![
                ChatMessage::system(RESUME_REVIEW_SYSTEM),
                ChatMessage::user(format!(
                    "目标岗位方向：{target_role}{job_context}\n\n求职者简历正文：\n{resume_text}"
                )),
            ],
            max_tokens: None,
            temperature: Some(0.2),
            json_mode: true,
        };

        let (result, used_model) = match tokio::time::timeout(
            RESUME_REVIEW_TIMEOUT,
            chat_json::<ResumeReviewResult>(provider.as_ref(), req),
        )
        .await
        {
            Ok(Ok(pair)) => pair,
            Ok(Err(e)) => {
                let err = AppErrorPayload::from_ai(&e, Some(&provider_info));
                on_progress(ResumeReviewProgress::new("error", 100, err.message.clone()));
                return Err(err);
            }
            Err(_) => {
                let err = AppErrorPayload::new(
                    "ai.timeout",
                    format!(
                        "AI 简历诊断超过 {} 秒超时（当前模型响应较慢或为推理模型），请重试或换用更快的模型。",
                        RESUME_REVIEW_TIMEOUT.as_secs()
                    ),
                );
                on_progress(ResumeReviewProgress::new("error", 100, err.message.clone()));
                return Err(err);
            }
        };

        on_progress(ResumeReviewProgress::new(
            "saving",
            90,
            "AI 诊断完成，正在保存报告...",
        ));

        let now = now_unix();
        let record_id = Uuid::new_v4().to_string();
        let result_json = serde_json::to_string(&result)
            .map_err(|e| AppErrorPayload::new("core.internal", e.to_string()))?;

        self.analysis_repo.save(&AnalysisRecord {
            id: record_id.clone(),
            kind: "resume_review".into(),
            target_id: input.job_id,
            resume_id: Some(resume.id),
            input_hash,
            model_id: used_model.clone(),
            prompt_version: RESUME_REVIEW_VERSION.into(),
            result_json,
            created_at: now,
        })?;

        on_progress(ResumeReviewProgress::new(
            "done",
            100,
            "简历诊断报告已生成！",
        ));

        Ok(ResumeReviewResponse {
            record_id,
            result,
            cached: false,
            model_id: used_model,
            created_at: now,
        })
    }

    pub fn list_resume_reviews(&self) -> Result<Vec<ResumeReviewResponse>, AppErrorPayload> {
        let records = self.analysis_repo.list_by_kind("resume_review", None, 20)?;
        let mut out = Vec::new();
        for rec in records {
            if let Ok(result) = serde_json::from_str::<ResumeReviewResult>(&rec.result_json) {
                out.push(ResumeReviewResponse {
                    record_id: rec.id,
                    result,
                    cached: true,
                    model_id: rec.model_id,
                    created_at: rec.created_at,
                });
            }
        }
        Ok(out)
    }

    // ---------- 职位详情 AI 匹配度分析（PRD 4.3） ----------

    pub async fn analyze_job(
        &self,
        input: JobAnalyzeInput,
    ) -> Result<JobInsightResponse, AppErrorPayload> {
        self.analyze_job_with_progress(input, |_| {}).await
    }

    pub async fn analyze_job_with_progress(
        &self,
        input: JobAnalyzeInput,
        on_progress: impl Fn(JobAnalyzeProgress) + Send + Sync,
    ) -> Result<JobInsightResponse, AppErrorPayload> {
        on_progress(JobAnalyzeProgress::new(
            &input.job_id,
            "preparing",
            15,
            "正在加载本地简历与职位 JD 并执行敏感信息脱敏...",
        ));

        let profile = self.profile_repo.get_default()?;
        let resume = profile.current_resume.ok_or_else(|| {
            AppErrorPayload::new("profile.no_resume", "请先在「简历档案」导入你的简历")
        })?;
        let stored_job = self.job_repo.get(&input.job_id)?.ok_or_else(|| {
            AppErrorPayload::new("core.not_found", format!("job {}", input.job_id))
        })?;

        let (provider, model_id, provider_info) = self.ai.resolve_default_provider()?;
        let resume_text = prepare_resume_for_ai(
            &resume.raw_text,
            resume.redact_pii,
            resume.structured.name.as_deref(),
        );
        let job_summary = format!(
            "职位：{}\n公司：{}（规模：{}，阶段：{}，行业：{}）\n城市：{}\n薪资：{:?}\n技能标签：{}\nHR 活跃度：{}\nJD 正文：\n{}",
            stored_job.job.title,
            stored_job.job.company,
            stored_job.company_size.as_deref().unwrap_or("未知"),
            stored_job.financing_stage.as_deref().unwrap_or("未知"),
            stored_job.industry.as_deref().unwrap_or("未知"),
            stored_job.job.city,
            stored_job.job.salary,
            stored_job.job.skills.join(", "),
            stored_job.hr_active.as_deref().unwrap_or("未知"),
            stored_job.job.description,
        );

        let input_hash = stable_hash(&[
            "job_insight",
            JOB_INSIGHT_VERSION,
            &model_id,
            &stored_job.id,
            &job_summary,
            &resume_text,
        ]);

        on_progress(JobAnalyzeProgress::new(
            &stored_job.id,
            "checking_cache",
            30,
            if input.force_refresh {
                "已开启强制重新分析，准备请求 AI 模型..."
            } else {
                "正在检查是否已有同简历同 JD 的本地缓存..."
            },
        ));

        if !input.force_refresh
            && let Some(cached) = self
                .analysis_repo
                .find_by_hash("job_insight", &input_hash)?
            && let Ok(parsed) = serde_json::from_str::<JobInsightResult>(&cached.result_json)
        {
            on_progress(JobAnalyzeProgress::new(
                &stored_job.id,
                "done",
                100,
                "已命中本地缓存报告！",
            ));
            return Ok(JobInsightResponse {
                record_id: cached.id,
                job_id: stored_job.id,
                result: parsed,
                cached: true,
                model_id: cached.model_id,
                created_at: cached.created_at,
            });
        }

        on_progress(JobAnalyzeProgress::new(
            &stored_job.id,
            "calling_ai",
            50,
            format!(
                "正在调用 AI 模型（{model_id}）深度比对简历与 JD（通常需 10~30 秒，最长等待 {} 秒）...",
                JOB_ANALYZE_TIMEOUT.as_secs()
            ),
        ));

        let req = ChatRequest {
            model: model_id.clone(),
            messages: vec![
                ChatMessage::system(JOB_INSIGHT_SYSTEM),
                ChatMessage::user(format!(
                    "=== 目标职位信息 ===\n{job_summary}\n\n=== 求职者简历 ===\n{resume_text}"
                )),
            ],
            max_tokens: None,
            temperature: Some(0.2),
            json_mode: true,
        };

        let (result, used_model) = match tokio::time::timeout(
            JOB_ANALYZE_TIMEOUT,
            chat_json::<JobInsightResult>(provider.as_ref(), req),
        )
        .await
        {
            Ok(Ok(pair)) => pair,
            Ok(Err(e)) => {
                let err = AppErrorPayload::from_ai(&e, Some(&provider_info));
                on_progress(JobAnalyzeProgress::new(
                    &stored_job.id,
                    "error",
                    100,
                    err.message.clone(),
                ));
                return Err(err);
            }
            Err(_) => {
                let err = AppErrorPayload::new(
                    "ai.timeout",
                    format!(
                        "AI 匹配度分析超过 {} 秒超时（当前模型响应较慢或为推理模型），请重试或换用更快的模型。",
                        JOB_ANALYZE_TIMEOUT.as_secs()
                    ),
                );
                on_progress(JobAnalyzeProgress::new(
                    &stored_job.id,
                    "error",
                    100,
                    err.message.clone(),
                ));
                return Err(err);
            }
        };

        on_progress(JobAnalyzeProgress::new(
            &stored_job.id,
            "saving",
            90,
            "AI 分析完成，正在保存匹配度深度报告...",
        ));

        let now = now_unix();
        let record_id = Uuid::new_v4().to_string();
        let result_json = serde_json::to_string(&result)
            .map_err(|e| AppErrorPayload::new("core.internal", e.to_string()))?;

        self.analysis_repo.save(&AnalysisRecord {
            id: record_id.clone(),
            kind: "job_insight".into(),
            target_id: Some(stored_job.id.clone()),
            resume_id: Some(resume.id),
            input_hash,
            model_id: used_model.clone(),
            prompt_version: JOB_INSIGHT_VERSION.into(),
            result_json,
            created_at: now,
        })?;

        on_progress(JobAnalyzeProgress::new(
            &stored_job.id,
            "done",
            100,
            "匹配度深度分析完成！",
        ));

        Ok(JobInsightResponse {
            record_id,
            job_id: stored_job.id,
            result,
            cached: false,
            model_id: used_model,
            created_at: now,
        })
    }

    pub fn latest_job_insight(
        &self,
        job_id: &str,
    ) -> Result<Option<JobInsightResponse>, AppErrorPayload> {
        let list = self
            .analysis_repo
            .list_by_kind("job_insight", Some(job_id), 1)?;
        if let Some(rec) = list.into_iter().next()
            && let Ok(result) = serde_json::from_str::<JobInsightResult>(&rec.result_json)
        {
            return Ok(Some(JobInsightResponse {
                record_id: rec.id,
                job_id: job_id.to_string(),
                result,
                cached: true,
                model_id: rec.model_id,
                created_at: rec.created_at,
            }));
        }
        Ok(None)
    }

    // ---------- 能力标签（PRD 4.5） ----------

    pub async fn generate_skill_map(
        &self,
        input: SkillMapInput,
    ) -> Result<SkillMapReport, AppErrorPayload> {
        self.generate_skill_map_with_progress(input, |_| {}).await
    }

    pub async fn generate_skill_map_with_progress(
        &self,
        input: SkillMapInput,
        on_progress: impl Fn(SkillMapProgress) + Send + Sync,
    ) -> Result<SkillMapReport, AppErrorPayload> {
        let keyword = input.keyword.trim();
        if keyword.is_empty() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "请输入目标职位关键词",
            ));
        }

        on_progress(SkillMapProgress::new(
            "preparing",
            15,
            format!("正在检索本地「{keyword}」相关岗位 JD 与简历技能..."),
        ));

        let kw_lower = keyword.to_lowercase();
        let city = input
            .city
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let cached_jobs = self.job_repo.list(None, 200)?;
        let mut matched_jobs: Vec<_> = cached_jobs
            .into_iter()
            .filter(|item| {
                let title_match = item.job.title.to_lowercase().contains(&kw_lower)
                    || item
                        .job
                        .skills
                        .iter()
                        .any(|s| s.to_lowercase().contains(&kw_lower));
                let city_match = city
                    .as_deref()
                    .map(|c| item.job.city.contains(c))
                    .unwrap_or(true);
                title_match && city_match
            })
            .collect();

        // 优先采样有完整 JD 正文和技能标签的岗位，避免空正文卡片挤占样本配额
        matched_jobs.sort_by(|a, b| {
            let a_desc = a.job.description.trim().len();
            let b_desc = b.job.description.trim().len();
            let a_has_desc = a_desc > 0;
            let b_has_desc = b_desc > 0;
            b_has_desc
                .cmp(&a_has_desc)
                .then_with(|| b_desc.cmp(&a_desc))
                .then_with(|| b.job.skills.len().cmp(&a.job.skills.len()))
        });

        let mut jd_samples: Vec<String> = matched_jobs
            .into_iter()
            .take(20)
            .map(|item| {
                let desc: String = item.job.description.chars().take(800).collect();
                let desc_part = if desc.trim().is_empty() {
                    "（仅列表摘要，暂无完整 JD 正文）"
                } else {
                    desc.trim()
                };
                format!(
                    "【{} @ {} | 技能：{}】\n{}",
                    item.job.title,
                    item.job.company,
                    item.job.skills.join(", "),
                    desc_part
                )
            })
            .collect();

        for extra in input.extra_jds {
            let trimmed = extra.trim();
            if !trimmed.is_empty() {
                let snippet: String = trimmed.chars().take(1200).collect();
                jd_samples.push(format!("【用户补充 JD】\n{snippet}"));
            }
        }

        let sample_count = jd_samples.len();
        let profile = self.profile_repo.get_default()?;
        let user_skills = profile
            .current_resume
            .as_ref()
            .map(|r| r.structured.skills.clone())
            .unwrap_or_default();

        on_progress(SkillMapProgress::new(
            "sampling",
            32,
            if sample_count > 0 {
                format!("已聚合 {sample_count} 份 JD 样本与简历技能，准备调用 AI 提炼能力画像...")
            } else {
                "本地暂无匹配样本，将结合市场主流要求生成能力画像...".to_string()
            },
        ));

        let (provider, model_id, provider_info) = self.ai.resolve_default_provider()?;
        let sample_section = if jd_samples.is_empty() {
            format!(
                "当前本地暂无已抓取的“{keyword}”JD 样本，请基于该岗位在当前中国技术招聘市场的主流热门 JD 要求进行汇总（并在 summary 中说明未提供本地样本，结果基于市场常规要求）。"
            )
        } else {
            format!(
                "以下是共 {sample_count} 份“{keyword}”相关 JD 样本：\n\n{}",
                jd_samples.join("\n\n---\n\n")
            )
        };

        on_progress(SkillMapProgress::new(
            "calling_ai",
            50,
            format!(
                "正在调用 AI 模型（{model_id}）归纳核心能力标签与过滤不合理要求（通常需 10~30 秒，最长等待 {} 秒）...",
                SKILL_MAP_TIMEOUT.as_secs()
            ),
        ));

        let req = ChatRequest {
            model: model_id,
            messages: vec![
                ChatMessage::system(SKILL_MAP_SYSTEM),
                ChatMessage::user(format!(
                    "提示词版本：{SKILL_MAP_VERSION}\n目标职位：{keyword}\n城市：{}\n用户当前简历技能：{}\n\n{sample_section}",
                    city.as_deref().unwrap_or("不限"),
                    if user_skills.is_empty() {
                        "暂未填写".into()
                    } else {
                        user_skills.join(", ")
                    }
                )),
            ],
            max_tokens: None,
            temperature: Some(0.2),
            json_mode: true,
        };

        let (payload, used_model) = match tokio::time::timeout(
            SKILL_MAP_TIMEOUT,
            chat_json::<SkillMapAiPayload>(provider.as_ref(), req),
        )
        .await
        {
            Ok(Ok(pair)) => pair,
            Ok(Err(e)) => {
                let err = AppErrorPayload::from_ai(&e, Some(&provider_info));
                on_progress(SkillMapProgress::new("error", 100, err.message.clone()));
                return Err(err);
            }
            Err(_) => {
                let err = AppErrorPayload::new(
                    "ai.timeout",
                    format!(
                        "AI 生成能力画像超过 {} 秒超时（当前模型响应较慢或为推理模型），请重试或换用更快的模型。",
                        SKILL_MAP_TIMEOUT.as_secs()
                    ),
                );
                on_progress(SkillMapProgress::new("error", 100, err.message.clone()));
                return Err(err);
            }
        };

        on_progress(SkillMapProgress::new(
            "saving",
            90,
            "AI 分析完成，正在保存能力画像报告...",
        ));

        let report = SkillMapReport {
            id: Uuid::new_v4().to_string(),
            keyword: keyword.to_string(),
            city,
            sample_count,
            summary: payload.summary,
            tags: payload.tags,
            filtered_out: payload.filtered_out,
            model_id: used_model,
            created_at: now_unix(),
        };
        self.skill_map_repo.save(&report)?;

        on_progress(SkillMapProgress::new(
            "done",
            100,
            "岗位能力画像已生成！",
        ));

        Ok(report)
    }

    pub fn list_skill_maps(&self) -> Result<Vec<SkillMapReport>, AppErrorPayload> {
        Ok(self.skill_map_repo.list(20)?)
    }

    // ---------- 能力测验（PRD 4.6） ----------

    pub async fn generate_quiz(
        &self,
        input: QuizGenerateInput,
    ) -> Result<QuizRecord, AppErrorPayload> {
        let profile = self.profile_repo.get_default()?;
        let skills = if !input.skills.is_empty() {
            input.skills
        } else {
            profile
                .current_resume
                .as_ref()
                .map(|r| r.structured.skills.clone())
                .unwrap_or_default()
        };

        if skills.is_empty() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "请先导入简历或手动输入至少一项要测验的技术技能",
            ));
        }

        let years = profile
            .current_resume
            .as_ref()
            .map(|r| r.structured.years_of_experience)
            .unwrap_or(2);
        let difficulty = input.difficulty.unwrap_or_else(|| {
            if years <= 1 {
                "junior".into()
            } else if years <= 4 {
                "mid".into()
            } else {
                "senior".into()
            }
        });
        let count = input.question_count.unwrap_or(8).clamp(3, 20);

        let (provider, model_id, provider_info) = self.ai.resolve_default_provider()?;
        let req = ChatRequest {
            model: model_id,
            messages: vec![
                ChatMessage::system(SKILL_QUIZ_GENERATE_SYSTEM),
                ChatMessage::user(format!(
                    "提示词版本：{SKILL_QUIZ_GENERATE_VERSION}\n待测技能：{}\n难度：{difficulty}（求职者工作年限约 {years} 年）\n题量：共 {count} 题（包含单选、多选、判断以及 1-2 道简答题）。",
                    skills.join(", ")
                )),
            ],
            max_tokens: None,
            temperature: Some(0.3),
            json_mode: true,
        };

        let (payload, used_model) = chat_json::<QuizGenerateAiPayload>(provider.as_ref(), req)
            .await
            .map_err(|e| AppErrorPayload::from_ai(&e, Some(&provider_info)))?;

        let quiz = QuizRecord {
            id: Uuid::new_v4().to_string(),
            title: payload.title,
            difficulty,
            skills,
            questions: payload.questions,
            model_id: used_model,
            created_at: now_unix(),
        };
        self.quiz_repo.save_quiz(&quiz)?;
        Ok(quiz)
    }

    pub fn list_quizzes(&self) -> Result<Vec<QuizRecord>, AppErrorPayload> {
        Ok(self.quiz_repo.list_quizzes(20)?)
    }

    pub async fn submit_quiz(
        &self,
        input: QuizSubmitInput,
    ) -> Result<QuizAttemptReport, AppErrorPayload> {
        let quiz = self.quiz_repo.get_quiz(&input.quiz_id)?.ok_or_else(|| {
            AppErrorPayload::new("core.not_found", format!("quiz {}", input.quiz_id))
        })?;

        let ans_map: HashMap<&str, &UserAnswer> = input
            .answers
            .iter()
            .map(|a| (a.question_id.as_str(), a))
            .collect();

        // 1. 客观题本地判分，收集需要 AI 判分的简答题
        let mut graded: Vec<GradedQuestion> = Vec::with_capacity(quiz.questions.len());
        let mut short_answer_prompts: Vec<String> = Vec::new();

        for q in &quiz.questions {
            let default_ans = UserAnswer {
                question_id: q.id.clone(),
                selected: Vec::new(),
                text_answer: None,
                reported_invalid: false,
            };
            let ans = ans_map.get(q.id.as_str()).copied().unwrap_or(&default_ans);

            if q.kind == QuestionType::ShortAnswer {
                if ans.reported_invalid {
                    graded.push(GradedQuestion {
                        question_id: q.id.clone(),
                        skill: q.skill.clone(),
                        score: 0,
                        max_score: 0,
                        is_correct: false,
                        excluded_as_invalid: true,
                        feedback: "已标记为题目有误，本题不计入总分。".into(),
                        reference_answer: q.reference_explanation.clone(),
                    });
                } else {
                    short_answer_prompts.push(format!(
                        "题号：{}（技能：{}）\n题目：{}\n参考要点：{}\n参考解析：{}\n用户作答：{}",
                        q.id,
                        q.skill,
                        q.prompt,
                        q.correct_answers.join("；"),
                        q.reference_explanation,
                        ans.text_answer.as_deref().unwrap_or("（未作答）")
                    ));
                    graded.push(GradedQuestion {
                        question_id: q.id.clone(),
                        skill: q.skill.clone(),
                        score: 0,
                        max_score: 100,
                        is_correct: false,
                        excluded_as_invalid: false,
                        feedback: "等待 AI 评分".into(),
                        reference_answer: q.reference_explanation.clone(),
                    });
                }
            } else {
                graded.push(grade_objective_question(q, ans));
            }
        }

        // 2. 调用 AI 对简答题打分 + 汇总技能掌握度与提升方案
        let (provider, model_id, provider_info) = self.ai.resolve_default_provider()?;
        let objective_summary: Vec<String> = graded
            .iter()
            .filter(|g| g.feedback != "等待 AI 评分")
            .map(|g| {
                format!(
                    "- 题号 {}（{}）：{}/{}（有误排除：{}）",
                    g.question_id, g.skill, g.score, g.max_score, g.excluded_as_invalid
                )
            })
            .collect();

        let req = ChatRequest {
            model: model_id,
            messages: vec![
                ChatMessage::system(SKILL_QUIZ_GRADE_SYSTEM),
                ChatMessage::user(format!(
                    "提示词版本：{SKILL_QUIZ_GRADE_VERSION}\n测验标题：{}（难度：{}）\n考察技能：{}\n\n客观题本地判分结果：\n{}\n\n待评分简答题：\n{}",
                    quiz.title,
                    quiz.difficulty,
                    quiz.skills.join(", "),
                    objective_summary.join("\n"),
                    if short_answer_prompts.is_empty() {
                        "无简答题".into()
                    } else {
                        short_answer_prompts.join("\n\n")
                    }
                )),
            ],
            max_tokens: None,
            temperature: Some(0.2),
            json_mode: true,
        };

        let (ai_grade, _) = chat_json::<QuizGradeAiPayload>(provider.as_ref(), req)
            .await
            .map_err(|e| AppErrorPayload::from_ai(&e, Some(&provider_info)))?;

        // 回填简答题分数
        let sa_map: HashMap<&str, &ShortAnswerGradeItem> = ai_grade
            .short_answer_grades
            .iter()
            .map(|s| (s.question_id.as_str(), s))
            .collect();
        for g in &mut graded {
            if let Some(sa) = sa_map.get(g.question_id.as_str()) {
                g.score = sa.score.min(100);
                g.is_correct = g.score >= 60;
                g.feedback = sa.feedback.clone();
            }
        }

        let (earned, possible): (u32, u32) = graded.iter().fold((0, 0), |(e, p), g| {
            if g.excluded_as_invalid {
                (e, p)
            } else {
                (e + u32::from(g.score), p + u32::from(g.max_score))
            }
        });
        let total_score = (earned * 100).checked_div(possible).unwrap_or(0).min(100) as u8;

        let attempt = QuizAttemptReport {
            id: Uuid::new_v4().to_string(),
            quiz_id: quiz.id,
            total_score,
            graded_questions: graded,
            skill_mastery: ai_grade.skill_mastery,
            summary: ai_grade.summary,
            improvement_plan: ai_grade.improvement_plan,
            created_at: now_unix(),
        };
        self.quiz_repo.save_attempt(&attempt)?;
        Ok(attempt)
    }

    pub fn list_quiz_attempts(
        &self,
        quiz_id: Option<&str>,
    ) -> Result<Vec<QuizAttemptReport>, AppErrorPayload> {
        Ok(self.quiz_repo.list_attempts(quiz_id, 20)?)
    }
}

fn prepare_resume_for_ai(raw_text: &str, should_redact: bool, name: Option<&str>) -> String {
    if should_redact {
        redact_pii(raw_text, name).redacted_text
    } else {
        raw_text.to_string()
    }
}

fn stable_hash(parts: &[&str]) -> String {
    let mut hasher = DefaultHasher::new();
    for p in parts {
        p.hash(&mut hasher);
        0xffu8.hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
