//! 职位源会话、搜索抓取、本地缓存过滤、匹配排序与标记服务（PRD 4.2）。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use jf_core::domain::{Education, Job, SalaryRange, SourceId, SourceJobId};
use jf_core::features::{JobMark, JobMarkKind, JobRepository, ScoreBasis, ScoredJob, StoredJob};
use jf_core::matching::{Weights, score_honest};
use jf_core::ports::{BrowserPort, JobQuery, SessionStatus, SourceError};
use jf_core::profile::{ProfileRepository, is_tech_role, job_dedup_key};
use jf_sources::{SourceDescriptor, SourceRegistry, builtin_sources};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::AppErrorPayload;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSearchInput {
    pub source_id: String,
    pub keyword: String,
    pub city: Option<String>,
    #[serde(default = "default_page")]
    pub page: u32,
}

fn default_page() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSearchResponse {
    pub jobs: Vec<ScoredJob>,
    pub has_more: bool,
    pub fetched_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JobListFilter {
    pub source_id: Option<String>,
    pub keyword: Option<String>,
    pub city: Option<String>,
    /// `"score"`（默认）| `"salary"` | `"latest"`
    pub sort_by: Option<String>,
    #[serde(default)]
    pub include_not_interested: bool,
    #[serde(default)]
    pub only_favorites: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualJobInput {
    pub title: String,
    pub company: String,
    pub city: String,
    pub district: Option<String>,
    pub salary_min: Option<u32>,
    pub salary_max: Option<u32>,
    pub salary_months: Option<u8>,
    pub min_years: Option<u8>,
    pub education: Option<Education>,
    #[serde(default)]
    pub skills: Vec<String>,
    pub description: String,
    pub url: Option<String>,
    pub company_size: Option<String>,
    pub financing_stage: Option<String>,
    pub industry: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobMarkInput {
    pub job_id: String,
    pub kind: Option<JobMarkKind>,
    pub reason: Option<String>,
}

pub struct JobService {
    sources: SourceRegistry,
    browser: Arc<dyn BrowserPort>,
    job_repo: Arc<dyn JobRepository>,
    profile_repo: Arc<dyn ProfileRepository>,
}

impl JobService {
    pub fn new(
        sources: SourceRegistry,
        browser: Arc<dyn BrowserPort>,
        job_repo: Arc<dyn JobRepository>,
        profile_repo: Arc<dyn ProfileRepository>,
    ) -> Self {
        Self {
            sources,
            browser,
            job_repo,
            profile_repo,
        }
    }

    pub fn list_sources(&self) -> Vec<SourceDescriptor> {
        builtin_sources()
    }

    pub async fn open_login(&self, source_id: &str) -> Result<(), AppErrorPayload> {
        let desc = builtin_sources()
            .into_iter()
            .find(|s| s.id.0 == source_id)
            .ok_or_else(|| {
                AppErrorPayload::new("core.not_found", format!("unknown source {source_id}"))
            })?;
        self.browser
            .open_login(&desc.login_url)
            .await
            .map_err(map_source_error)
    }

    pub async fn open_job_page(&self, job_id: &str) -> Result<(), AppErrorPayload> {
        let stored = self
            .job_repo
            .get(job_id)?
            .ok_or_else(|| AppErrorPayload::new("core.not_found", format!("job {job_id}")))?;
        let url = stored.job.url.trim();
        if !url.starts_with("https://") {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "该职位未附带有效的原平台 https 链接",
            ));
        }
        let window_title = if stored.job.company.trim().is_empty() {
            format!("{} — JobFinder 内置浏览器", stored.job.title)
        } else {
            format!(
                "{} · {} — JobFinder 内置浏览器",
                stored.job.title, stored.job.company
            )
        };
        self.browser
            .open_job_page(url, Some(&window_title))
            .await
            .map_err(map_source_error)
    }

    pub async fn check_session(&self, source_id: &str) -> Result<SessionStatus, AppErrorPayload> {
        let src = self.sources.get(source_id).ok_or_else(|| {
            AppErrorPayload::new("core.not_found", format!("unknown source {source_id}"))
        })?;
        src.session().await.map_err(map_source_error)
    }

    pub async fn search_remote(
        &self,
        input: JobSearchInput,
    ) -> Result<JobSearchResponse, AppErrorPayload> {
        let query = JobQuery {
            keyword: input.keyword.trim().to_string(),
            city: input
                .city
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
        };
        if query.keyword.is_empty() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "请输入职位关键词后再搜索",
            ));
        }

        let (fetched, has_more) = self
            .sources
            .search_stored(&input.source_id, &query, input.page.max(1))
            .await
            .map_err(map_source_error)?;

        let fetched_count = fetched.len();
        self.job_repo.upsert_batch(&fetched)?;

        let scored = self.score_and_sort(
            fetched,
            &JobListFilter {
                sort_by: Some("score".into()),
                include_not_interested: false,
                ..Default::default()
            },
        )?;

        Ok(JobSearchResponse {
            jobs: scored,
            has_more,
            fetched_count,
        })
    }

    pub fn list_cached(&self, filter: JobListFilter) -> Result<Vec<ScoredJob>, AppErrorPayload> {
        let raw = self.job_repo.list(filter.source_id.as_deref(), 500)?;
        self.score_and_sort(raw, &filter)
    }

    pub fn import_manual(&self, input: ManualJobInput) -> Result<ScoredJob, AppErrorPayload> {
        let title = input.title.trim();
        let company = input.company.trim();
        let city = input.city.trim();
        if title.is_empty() || company.is_empty() || city.is_empty() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "职位名、公司名和城市不能为空",
            ));
        }
        if !is_tech_role(title, &input.description) {
            return Err(AppErrorPayload::new(
                "job.non_tech_role",
                "首期仅支持技术类岗位（研发、测试、运维、数据、算法、安全等）",
            ));
        }

        let source_job_id = Uuid::new_v4().to_string();
        let id = format!("manual:{source_job_id}");
        let salary = match (input.salary_min, input.salary_max) {
            (Some(min), Some(max)) => Some(SalaryRange {
                min,
                max: max.max(min),
                months: input.salary_months.unwrap_or(12),
            }),
            (Some(min), None) => Some(SalaryRange {
                min,
                max: min,
                months: input.salary_months.unwrap_or(12),
            }),
            _ => None,
        };
        let stored = StoredJob {
            id: id.clone(),
            job: Job {
                source: SourceId("manual".into()),
                source_job_id: SourceJobId(source_job_id),
                title: title.to_string(),
                company: company.to_string(),
                city: city.to_string(),
                district: input.district,
                salary,
                salary_note: None,
                min_years: input.min_years,
                education: input.education.unwrap_or(Education::Any),
                skills: input.skills,
                description: input.description,
                url: input
                    .url
                    .filter(|u| u.starts_with("https://"))
                    .unwrap_or_default(),
            },
            company_size: input.company_size,
            financing_stage: input.financing_stage,
            industry: input.industry,
            hr_name: None,
            hr_active: None,
            benefits: Vec::new(),
            dedup_key: job_dedup_key(company, title, city),
            fetched_at: now_unix(),
        };

        self.job_repo.upsert_batch(std::slice::from_ref(&stored))?;
        let mut scored = self.score_and_sort(
            vec![stored],
            &JobListFilter {
                include_not_interested: true,
                ..Default::default()
            },
        )?;
        Ok(scored.remove(0))
    }

    pub async fn get_detail(
        &self,
        job_id: &str,
        refresh_remote: bool,
    ) -> Result<ScoredJob, AppErrorPayload> {
        let mut stored = self
            .job_repo
            .get(job_id)?
            .ok_or_else(|| AppErrorPayload::new("core.not_found", format!("job {job_id}")))?;

        if refresh_remote && stored.job.source.0 != "manual" {
            let fresh = self
                .sources
                .detail_stored_with_url(
                    &stored.job.source.0,
                    &stored.job.source_job_id,
                    Some(&stored.job.url),
                )
                .await
                .map_err(map_source_error)?;

            // 用详情页信息补全已有缓存，保留列表页中更完整的字段（如原链接、公司、城市等）
            let mut merged = stored;
            if !fresh.job.title.trim().is_empty() {
                merged.job.title = fresh.job.title;
            }
            if !fresh.job.company.trim().is_empty()
                && !jf_sources::boss::is_suspicious_company(&fresh.job.company, &merged.job.title)
            {
                merged.job.company = fresh.job.company;
            }
            if !fresh.job.city.trim().is_empty() {
                merged.job.city = fresh.job.city;
            }
            if fresh.job.district.is_some() {
                merged.job.district = fresh.job.district;
            }
            if fresh.job.salary.is_some() {
                merged.job.salary = fresh.job.salary;
                merged.job.salary_note = fresh.job.salary_note;
            } else if merged.job.salary.is_none() && fresh.job.salary_note.is_some() {
                merged.job.salary_note = fresh.job.salary_note;
            }
            if fresh.job.min_years.is_some() {
                merged.job.min_years = fresh.job.min_years;
            }
            if fresh.job.education != Education::Any {
                merged.job.education = fresh.job.education;
            }
            if !fresh.job.skills.is_empty() {
                merged.job.skills = fresh.job.skills;
            }
            if !fresh.job.description.trim().is_empty() {
                merged.job.description = fresh.job.description;
            }
            if fresh.company_size.is_some() {
                merged.company_size = fresh.company_size;
            }
            if fresh.financing_stage.is_some() {
                merged.financing_stage = fresh.financing_stage;
            }
            if fresh.industry.is_some() {
                merged.industry = fresh.industry;
            }
            if fresh.hr_name.is_some() {
                merged.hr_name = fresh.hr_name;
            }
            if fresh.hr_active.is_some() {
                merged.hr_active = fresh.hr_active;
            }
            if !fresh.benefits.is_empty() {
                merged.benefits = fresh.benefits;
            }
            merged.fetched_at = fresh.fetched_at;

            self.job_repo.upsert_batch(std::slice::from_ref(&merged))?;
            stored = merged;
        }

        let mut list = self.score_and_sort(
            vec![stored],
            &JobListFilter {
                include_not_interested: true,
                ..Default::default()
            },
        )?;
        Ok(list.remove(0))
    }

    pub fn set_mark(&self, input: JobMarkInput) -> Result<Vec<JobMark>, AppErrorPayload> {
        match input.kind {
            Some(kind) => {
                self.job_repo.set_mark(&JobMark {
                    job_id: input.job_id,
                    kind,
                    reason: input.reason,
                    updated_at: now_unix(),
                })?;
            }
            None => {
                self.job_repo.clear_mark(&input.job_id)?;
            }
        }
        Ok(self.job_repo.list_marks()?)
    }

    fn score_and_sort(
        &self,
        jobs: Vec<StoredJob>,
        filter: &JobListFilter,
    ) -> Result<Vec<ScoredJob>, AppErrorPayload> {
        let profile = self.profile_repo.get_default()?;
        let resume_data = profile
            .current_resume
            .as_ref()
            .map(|r| r.structured.to_matching_data());
        let prefs = profile.preferences.to_matching_prefs();
        let has_prefs =
            !prefs.keywords.is_empty() || !prefs.cities.is_empty() || prefs.salary.is_some();
        let prefs_opt = if has_prefs { Some(&prefs) } else { None };
        let weights = Weights::default();

        let marks: HashMap<String, JobMark> = self
            .job_repo
            .list_marks()?
            .into_iter()
            .map(|m| (m.job_id.clone(), m))
            .collect();

        let resume_skills_lower: HashSet<String> = resume_data
            .as_ref()
            .map(|r| r.skills.iter().map(|s| s.trim().to_lowercase()).collect())
            .unwrap_or_default();

        let kw = filter
            .keyword
            .as_deref()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let city = filter
            .city
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        // 跨平台按 dedup_key 去重（保留最新抓取的）
        let mut seen_dedup = HashSet::new();
        let mut scored: Vec<ScoredJob> = Vec::new();

        for mut item in jobs {
            sanitize_stored_job(&mut item);
            if !seen_dedup.insert(item.dedup_key.clone()) {
                continue;
            }
            let mark = marks.get(&item.id).cloned();
            if !filter.include_not_interested
                && mark.as_ref().map(|m| m.kind) == Some(JobMarkKind::NotInterested)
            {
                continue;
            }
            if filter.only_favorites && mark.as_ref().map(|m| m.kind) != Some(JobMarkKind::Favorite)
            {
                continue;
            }
            if let Some(c) = city
                && !item.job.city.contains(c)
            {
                continue;
            }
            if let Some(ref k) = kw {
                let hay = format!(
                    "{} {} {} {}",
                    item.job.title,
                    item.job.company,
                    item.job.skills.join(" "),
                    item.job.description
                )
                .to_lowercase();
                if !hay.contains(k) {
                    continue;
                }
            }

            let (match_score, score_basis) =
                score_honest(&item.job, resume_data.as_ref(), prefs_opt, &weights);
            let matched_skills = item
                .job
                .skills
                .iter()
                .filter(|s| resume_skills_lower.contains(&s.trim().to_lowercase()))
                .cloned()
                .collect();

            scored.push(ScoredJob {
                stored: item,
                score: match_score,
                score_basis,
                matched_skills,
                mark,
            });
        }

        let total_of = |j: &ScoredJob| j.score.as_ref().map(|s| s.total).unwrap_or(0);
        match filter.sort_by.as_deref() {
            Some("salary") => {
                scored.sort_by(|a, b| {
                    let sb = b.stored.job.salary.map(|s| s.max).unwrap_or(0);
                    let sa = a.stored.job.salary.map(|s| s.max).unwrap_or(0);
                    sb.cmp(&sa).then_with(|| total_of(b).cmp(&total_of(a)))
                });
            }
            Some("latest") => {
                scored.sort_by_key(|a| std::cmp::Reverse(a.stored.fetched_at));
            }
            _ => {
                scored.sort_by(|a, b| {
                    let rank_a = usize::from(a.score_basis != ScoreBasis::None);
                    let rank_b = usize::from(b.score_basis != ScoreBasis::None);
                    rank_b
                        .cmp(&rank_a)
                        .then_with(|| total_of(b).cmp(&total_of(a)))
                        .then_with(|| b.stored.fetched_at.cmp(&a.stored.fetched_at))
                });
            }
        }

        Ok(scored)
    }
}

fn map_source_error(err: SourceError) -> AppErrorPayload {
    match err {
        SourceError::NeedsUserAction => AppErrorPayload::new(
            "source.needs_user_action",
            "招聘平台触发了安全验证，请在弹出的窗口中亲自完成验证后再试（JobFinder 不自动绕过风控）",
        ),
        SourceError::NotLoggedIn => AppErrorPayload::new(
            "source.not_logged_in",
            "尚未登录该招聘平台，请先点击「登录账号」完成登录",
        ),
        SourceError::Throttled => AppErrorPayload::new(
            "source.throttled",
            "访问频率已达到本地保护上限，请稍后再试以保护你的账号安全",
        ),
        SourceError::Parse(msg) => AppErrorPayload::new("source.parse_error", msg),
        SourceError::Browser(msg) => AppErrorPayload::new("source.browser_error", msg),
    }
}

fn sanitize_stored_job(item: &mut StoredJob) {
    // 清理旧缓存中可能混入标题的 BOSS 私用区加密薪资字符
    if let Some(pua_idx) = item
        .job
        .title
        .char_indices()
        .find(|&(_, c)| ('\u{E000}'..='\u{F8FF}').contains(&c))
        .map(|(i, _)| i)
    {
        let cleaned = item.job.title[..pua_idx].trim();
        if !cleaned.is_empty() {
            item.job.title = cleaned.to_string();
        }
    }

    // 清理旧缓存中被详情页误覆盖为 "职位名\n薪资" 的异常公司名
    if jf_sources::boss::is_suspicious_company(&item.job.company, &item.job.title)
        && item.job.company.contains('\n')
    {
        item.job.company = "未知公司（见原站）".to_string();
    }

    // 去重 skills 与 benefits（保序）
    let mut seen_skills = HashSet::new();
    item.job.skills.retain(|s| {
        let t = s.trim();
        !t.is_empty() && seen_skills.insert(t.to_lowercase())
    });
    let mut seen_benefits = HashSet::new();
    item.benefits.retain(|b| {
        let t = b.trim();
        !t.is_empty() && seen_benefits.insert(t.to_lowercase())
    });

    // 清理 hr_name 中重复拼接的 hr_active
    if let (Some(name), Some(active)) = (item.hr_name.as_deref(), item.hr_active.as_deref()) {
        let active_trimmed = active.trim();
        if !active_trimmed.is_empty() && name.contains(active_trimmed) {
            let cleaned = name.replace(active_trimmed, "").trim().to_string();
            if !cleaned.is_empty() {
                item.hr_name = Some(cleaned);
            }
        }
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
