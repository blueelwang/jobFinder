//! 中华英才网平台适配器（PRD 4.2 JL-9，ARCHITECTURE 第 7 节）。
//!
//! 严格遵守合规边界：仅通过 `BrowserPort` 在用户本人登录会话中读取页面已呈现内容，
//! 受本地 `RequestThrottle` 控制；遇到验证码或风控页立即返回 `SourceError::NeedsUserAction`，
//! 不做任何自动绕过。

use std::sync::Arc;

use async_trait::async_trait;
use jf_core::domain::{Job, SourceId, SourceJobId};
use jf_core::features::StoredJob;
use jf_core::ports::{BrowserPort, JobPage, JobQuery, JobSource, SessionStatus, SourceError};
use jf_core::profile::{is_tech_role, job_dedup_key};
use serde::Deserialize;

use crate::parser::{
    encode_url_component, now_unix_secs, parse_education, parse_min_years, parse_salary,
};
use crate::throttle::RequestThrottle;

pub const SOURCE_ID: &str = "chinahr";
pub const LOGIN_URL: &str = "https://www.chinahr.com/";
pub const SESSION_CHECK_URL: &str = "https://www.chinahr.com/";

/// 检查中华英才网当前 WebView 登录态的只读脚本。
pub const SESSION_CHECK_SCRIPT: &str = r##"(() => {
  const href = location.href || "";
  const bodyText = (document.body && document.body.innerText) || "";
  if (
    /captcha|verify|antispider|callback\.58\.com/i.test(href) ||
    document.querySelector("#verifyCode, .geetest_panel, .captcha-box, .verify-box") ||
    (/安全验证|人机验证|滑动验证|访问过于频繁/.test(bodyText) && !document.querySelector(".jobList, .nav-user"))
  ) {
    return JSON.stringify({ challenge: true });
  }
  if (
    /passport|login/i.test(href) ||
    document.querySelector(".login-box, .btn-login, a[href*='login']")
  ) {
    const hasUser = Boolean(document.querySelector(".user-name, .nav-user, .login-user"));
    if (!hasUser) {
      return JSON.stringify({ logged_in: false, logged_out: true });
    }
  }
  const hasUser = Boolean(document.querySelector(".user-name, .nav-user, .login-user"));
  return JSON.stringify({ logged_in: hasUser, logged_out: !hasUser });
})()"##;

/// 抽取中华英才网搜索页已渲染职位列表的只读前端脚本。
pub const SEARCH_EXTRACT_SCRIPT: &str = r##"(() => {
  const href = location.href || "";
  const bodyText = (document.body && document.body.innerText) || "";
  if (
    /captcha|verify|antispider|callback\.58\.com/i.test(href) ||
    document.querySelector("#verifyCode, .geetest_panel, .captcha-box, .verify-box") ||
    (/安全验证|人机验证|滑动验证|访问过于频繁/.test(bodyText) && !document.querySelector(".jobList"))
  ) {
    return JSON.stringify({ challenge: true });
  }
  if (/passport|login/i.test(href) || document.querySelector(".login-panel, .passport-login")) {
    return JSON.stringify({ logged_out: true });
  }
  const cards = Array.from(document.querySelectorAll(".jobList .job-item, .jobList ul, .resultList .job-card"));
  const jobs = cards.map((card) => {
    const link = card.querySelector("a[href*='/job/'], .l1 a, .job-name a");
    const rawHref = link ? (link.getAttribute("href") || "") : "";
    const idMatch = rawHref.match(/\/job\/([^./?]+)/);
    const id = idMatch ? idMatch[1] : (card.getAttribute("data-id") || "");
    const title = (link?.textContent || card.querySelector(".job-name")?.textContent || "").trim();
    const company = (card.querySelector(".e3 a, .company-name")?.textContent || "").trim();
    const salary = (card.querySelector(".e2, .job-salary")?.textContent || "").trim();
    const metaText = (card.querySelector(".l2 .e1, .job-meta")?.textContent || "").trim();
    const parts = metaText.split(/[|｜/]/).map((s) => s.trim()).filter(Boolean);
    const city = parts[0] || (card.querySelector(".job-city")?.textContent || "").trim();
    const experience = parts[1] || "";
    const education = parts[2] || "";
    const skills = Array.from(card.querySelectorAll(".job-tags span, .welfare span"))
      .map((el) => (el.textContent || "").trim())
      .filter(Boolean);
    const companyMeta = (card.querySelector(".l2 .e3, .company-meta")?.textContent || "").trim();
    const companyParts = companyMeta.split(/[|｜/]/).map((s) => s.trim()).filter(Boolean);
    return {
      id,
      title,
      company,
      city,
      salary,
      experience,
      education,
      skills,
      description: "",
      industry: companyParts[0] || null,
      company_size: companyParts[1] || null,
      financing_stage: companyParts[2] || null,
      benefits: [],
      url: rawHref
    };
  }).filter((item) => item.id && item.title);
  const nextBtn = document.querySelector(".pageList a.next, .pagination a.next");
  const hasMore = Boolean(nextBtn && !nextBtn.classList.contains("disabled"));
  return JSON.stringify({ challenge: false, logged_out: false, has_more: hasMore, jobs });
})()"##;

/// 抽取中华英才网职位详情页已渲染内容的只读前端脚本。
pub const DETAIL_EXTRACT_SCRIPT: &str = r##"(() => {
  const href = location.href || "";
  const bodyText = (document.body && document.body.innerText) || "";
  if (
    /captcha|verify|antispider|callback\.58\.com/i.test(href) ||
    document.querySelector("#verifyCode, .geetest_panel, .captcha-box, .verify-box") ||
    (/安全验证|人机验证|滑动验证|访问过于频繁/.test(bodyText) && !document.querySelector(".job_intro_info, .job-detail"))
  ) {
    return JSON.stringify({ challenge: true });
  }
  if (/passport|login/i.test(href) || document.querySelector(".login-panel, .passport-login")) {
    return JSON.stringify({ logged_out: true });
  }
  const idMatch = href.match(/\/job\/([^./?]+)/);
  const id = idMatch ? idMatch[1] : "";
  const title = (document.querySelector(".job_name, .job-detail-header h1")?.textContent || "").trim();
  const salary = (document.querySelector(".job_price, .job-detail-header .salary")?.textContent || "").trim();
  const company = (document.querySelector(".job-company h4 a, .company-name")?.textContent || "").trim();
  const city = (document.querySelector(".job_loc, .job-city")?.textContent || "").trim();
  const experience = (document.querySelector(".job_exp, .job-exp")?.textContent || "").trim();
  const education = (document.querySelector(".job_edu, .job-edu")?.textContent || "").trim();
  const description = (document.querySelector(".job_intro_info, .job-description")?.textContent || "").trim();
  const skills = Array.from(document.querySelectorAll(".job_require_tags span, .skill-tags span"))
    .map((el) => (el.textContent || "").trim())
    .filter(Boolean);
  const benefits = Array.from(document.querySelectorAll(".job_fit_tags li, .welfare-tags span"))
    .map((el) => (el.textContent || "").trim())
    .filter(Boolean);
  const companySize = (document.querySelector(".company-size")?.textContent || "").trim() || null;
  const industry = (document.querySelector(".company-industry")?.textContent || "").trim() || null;
  const financingStage = (document.querySelector(".company-stage")?.textContent || "").trim() || null;
  return JSON.stringify({
    challenge: false,
    logged_out: false,
    id,
    title,
    company,
    city,
    salary,
    experience,
    education,
    skills,
    description,
    company_size: companySize,
    financing_stage: financingStage,
    industry,
    benefits,
    url: href
  });
})()"##;

/// 生成中华英才网标准网页搜索 URL。
pub fn search_url(query: &JobQuery, page: u32) -> String {
    let page = page.max(1);
    let encoded_kw = encode_url_component(query.keyword.trim());
    match query
        .city
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        Some(city) => {
            let encoded_city = encode_url_component(city.trim_end_matches('市'));
            format!("https://www.chinahr.com/sou/?key={encoded_kw}&city={encoded_city}&page={page}")
        }
        None => format!("https://www.chinahr.com/sou/?key={encoded_kw}&page={page}"),
    }
}

/// 生成中华英才网原平台职位详情页 URL。
pub fn job_url(id: &SourceJobId) -> String {
    format!("https://www.chinahr.com/job/{}.html", id.0)
}

#[derive(Debug, Default, Deserialize)]
struct RawSessionPayload {
    #[serde(default)]
    challenge: bool,
    #[serde(default, alias = "loggedOut")]
    logged_out: bool,
    #[serde(default, alias = "loggedIn")]
    logged_in: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct RawSearchPayload {
    #[serde(default)]
    challenge: bool,
    #[serde(default, alias = "loggedOut")]
    logged_out: bool,
    #[serde(default, alias = "hasMore")]
    has_more: bool,
    #[serde(default)]
    jobs: Vec<RawChinaHrJob>,
}

#[derive(Debug, Default, Deserialize)]
struct RawDetailEnvelope {
    #[serde(default)]
    challenge: bool,
    #[serde(default, alias = "loggedOut")]
    logged_out: bool,
    #[serde(default)]
    job: Option<RawChinaHrJob>,
    #[serde(flatten)]
    flat: RawChinaHrJob,
}

#[derive(Debug, Default, Deserialize)]
struct RawChinaHrJob {
    #[serde(default, alias = "source_job_id", alias = "job_id", alias = "jobId")]
    id: String,
    #[serde(default, alias = "job_name", alias = "jobName")]
    title: String,
    #[serde(default, alias = "company_name", alias = "companyName")]
    company: String,
    #[serde(default, alias = "cityName", alias = "location")]
    city: String,
    #[serde(default, alias = "area")]
    district: Option<String>,
    #[serde(default, alias = "salary_raw", alias = "salaryDesc")]
    salary: String,
    #[serde(default, alias = "min_years_raw", alias = "workYear")]
    experience: String,
    #[serde(default, alias = "degree")]
    education: String,
    #[serde(default, alias = "tags", alias = "labels")]
    skills: Vec<String>,
    #[serde(default, alias = "desc", alias = "jd")]
    description: String,
    #[serde(default, alias = "companySize")]
    company_size: Option<String>,
    #[serde(default, alias = "financingStage")]
    financing_stage: Option<String>,
    #[serde(default)]
    industry: Option<String>,
    #[serde(default, alias = "hrName")]
    hr_name: Option<String>,
    #[serde(default, alias = "hrActive")]
    hr_active: Option<String>,
    #[serde(default, alias = "welfare")]
    benefits: Vec<String>,
    #[serde(default)]
    url: String,
}

/// 解析中华英才网搜索页抽取脚本输出的 JSON。
///
/// - `challenge: true` -> `SourceError::NeedsUserAction`
/// - `logged_out: true` -> `SourceError::NotLoggedIn`
/// - 自动过滤非技术类岗位（`jf_core::profile::is_tech_role`）
/// - 为每个保留职位计算跨平台 `dedup_key`
pub fn parse_search_payload(raw_json: &str) -> Result<(Vec<StoredJob>, bool), SourceError> {
    let payload: RawSearchPayload = serde_json::from_str(raw_json)
        .map_err(|e| SourceError::Parse(format!("invalid chinahr search json: {e}")))?;

    if payload.challenge {
        return Err(SourceError::NeedsUserAction);
    }
    if payload.logged_out {
        return Err(SourceError::NotLoggedIn);
    }

    let fetched_at = now_unix_secs();
    let mut stored_jobs = Vec::with_capacity(payload.jobs.len());

    for raw in payload.jobs {
        let source_id = raw.id.trim().to_string();
        let title = raw.title.trim().to_string();
        if source_id.is_empty() || title.is_empty() {
            continue;
        }

        let role_context = build_role_context(&raw.description, &raw.skills);
        if !is_tech_role(&title, &role_context) {
            continue;
        }

        stored_jobs.push(build_stored_job(SourceJobId(source_id), raw, fetched_at));
    }

    Ok((stored_jobs, payload.has_more))
}

/// 解析中华英才网职位详情页抽取脚本输出的 JSON。
pub fn parse_detail_payload(id: &SourceJobId, raw_json: &str) -> Result<StoredJob, SourceError> {
    let envelope: RawDetailEnvelope = serde_json::from_str(raw_json)
        .map_err(|e| SourceError::Parse(format!("invalid chinahr detail json: {e}")))?;

    if envelope.challenge {
        return Err(SourceError::NeedsUserAction);
    }
    if envelope.logged_out {
        return Err(SourceError::NotLoggedIn);
    }

    let raw = envelope.job.unwrap_or(envelope.flat);
    if raw.title.trim().is_empty() {
        return Err(SourceError::Parse(
            "chinahr detail payload missing job title".into(),
        ));
    }

    let resolved_id = if raw.id.trim().is_empty() {
        id.clone()
    } else {
        SourceJobId(raw.id.trim().to_string())
    };

    Ok(build_stored_job(resolved_id, raw, now_unix_secs()))
}

fn build_role_context(description: &str, skills: &[String]) -> String {
    if skills.is_empty() {
        return description.to_string();
    }
    if description.is_empty() {
        return skills.join(" ");
    }
    format!("{description} {}", skills.join(" "))
}

fn split_city_and_district(
    raw_city: &str,
    raw_district: Option<String>,
) -> (String, Option<String>) {
    let trimmed_city = raw_city.trim();
    if let Some(d) = raw_district.filter(|s| !s.trim().is_empty()) {
        let city = trimmed_city
            .split(['-', '·', '/'])
            .next()
            .unwrap_or(trimmed_city)
            .trim()
            .to_string();
        return (city, Some(d.trim().to_string()));
    }

    if let Some((city, rest)) = trimmed_city.split_once(['-', '·', '/']) {
        let district = rest.trim();
        let district = if district.is_empty() {
            None
        } else {
            Some(district.to_string())
        };
        (city.trim().to_string(), district)
    } else {
        (trimmed_city.to_string(), None)
    }
}

fn resolve_job_url(id: &SourceJobId, raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed.to_string()
    } else if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.starts_with('/') {
        format!("https://www.chinahr.com{trimmed}")
    } else {
        job_url(id)
    }
}

fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    })
}

fn build_stored_job(source_job_id: SourceJobId, raw: RawChinaHrJob, fetched_at: i64) -> StoredJob {
    let title = raw.title.trim().to_string();
    let company = raw.company.trim().to_string();
    let (city, district) = split_city_and_district(&raw.city, raw.district);
    let salary = parse_salary(&raw.salary);
    let min_years = parse_min_years(&raw.experience);
    let education = parse_education(&raw.education);
    let skills: Vec<String> = raw
        .skills
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let benefits: Vec<String> = raw
        .benefits
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let url = resolve_job_url(&source_job_id, &raw.url);
    let dedup_key = job_dedup_key(&company, &title, &city);
    let id = format!("{SOURCE_ID}:{}", source_job_id.0);

    let job = Job {
        source: SourceId(SOURCE_ID.into()),
        source_job_id,
        title,
        company,
        city,
        district,
        salary,
        salary_note: if salary.is_none() && raw.salary.contains("面议") {
            Some("薪资面议".to_string())
        } else {
            None
        },
        min_years,
        education,
        skills,
        description: raw.description.trim().to_string(),
        url,
    };

    StoredJob {
        id,
        job,
        company_size: normalize_optional_text(raw.company_size),
        financing_stage: normalize_optional_text(raw.financing_stage),
        industry: normalize_optional_text(raw.industry),
        hr_name: normalize_optional_text(raw.hr_name),
        hr_active: normalize_optional_text(raw.hr_active),
        benefits,
        dedup_key,
        fetched_at,
    }
}

/// 中华英才网职位源适配器。
pub struct ChinaHrSource {
    browser: Arc<dyn BrowserPort>,
    throttle: RequestThrottle,
}

impl ChinaHrSource {
    pub fn new(browser: Arc<dyn BrowserPort>, throttle: RequestThrottle) -> Self {
        Self { browser, throttle }
    }

    pub fn with_default_throttle(browser: Arc<dyn BrowserPort>) -> Self {
        Self::new(browser, RequestThrottle::default())
    }

    /// 搜索职位并返回含扩展元信息与 `dedup_key` 的 `StoredJob` 列表。
    pub async fn search_stored(
        &self,
        query: &JobQuery,
        page: u32,
    ) -> Result<(Vec<StoredJob>, bool), SourceError> {
        self.throttle.acquire().await?;
        let url = search_url(query, page);
        let raw = self
            .browser
            .load_and_extract(&url, SEARCH_EXTRACT_SCRIPT)
            .await?;
        parse_search_payload(&raw)
    }

    /// 获取单个职位详情并返回 `StoredJob`。
    pub async fn detail_stored(&self, id: &SourceJobId) -> Result<StoredJob, SourceError> {
        self.throttle.acquire().await?;
        let url = job_url(id);
        let raw = self
            .browser
            .load_and_extract(&url, DETAIL_EXTRACT_SCRIPT)
            .await?;
        parse_detail_payload(id, &raw)
    }
}

#[async_trait]
impl JobSource for ChinaHrSource {
    fn id(&self) -> SourceId {
        SourceId(SOURCE_ID.into())
    }

    async fn session(&self) -> Result<SessionStatus, SourceError> {
        let raw = self
            .browser
            .load_and_extract(SESSION_CHECK_URL, SESSION_CHECK_SCRIPT)
            .await?;
        let payload: RawSessionPayload = serde_json::from_str(&raw)
            .map_err(|e| SourceError::Parse(format!("invalid chinahr session json: {e}")))?;

        if payload.challenge {
            return Err(SourceError::NeedsUserAction);
        }
        if payload.logged_out {
            return Ok(SessionStatus::LoggedOut);
        }
        match payload.logged_in {
            Some(true) => Ok(SessionStatus::LoggedIn),
            _ => Ok(SessionStatus::LoggedOut),
        }
    }

    async fn search(&self, query: &JobQuery, page: u32) -> Result<JobPage, SourceError> {
        let (stored, has_more) = self.search_stored(query, page).await?;
        Ok(JobPage {
            jobs: stored.into_iter().map(|s| s.job).collect(),
            has_more,
        })
    }

    async fn detail(&self, id: &SourceJobId) -> Result<Job, SourceError> {
        let stored = self.detail_stored(id).await?;
        Ok(stored.job)
    }

    fn job_url(&self, id: &SourceJobId) -> String {
        job_url(id)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use jf_core::domain::{Education, SalaryRange};

    use super::*;
    use crate::throttle::ThrottleConfig;

    struct FakeBrowser {
        response: String,
        last_url: Mutex<Option<String>>,
    }

    impl FakeBrowser {
        fn returning(response: impl Into<String>) -> Self {
            Self {
                response: response.into(),
                last_url: Mutex::new(None),
            }
        }

        fn last_url(&self) -> Option<String> {
            self.last_url.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl BrowserPort for FakeBrowser {
        async fn open_login(&self, _url: &str) -> Result<(), SourceError> {
            Ok(())
        }

        async fn load_and_extract(&self, url: &str, _script: &str) -> Result<String, SourceError> {
            *self.last_url.lock().unwrap() = Some(url.to_string());
            Ok(self.response.clone())
        }
    }

    const SAMPLE_SEARCH_JSON: &str = r#"{
        "challenge": false,
        "logged_out": false,
        "has_more": false,
        "jobs": [
            {
                "id": "chr_99001",
                "title": "Golang 服务端研发工程师",
                "company": "示例互娱科技",
                "city": "上海-浦东新区",
                "salary": "2万-3.5万·14薪",
                "experience": "5年以上",
                "education": "硕士",
                "skills": ["Go", "Kubernetes", "Redis"],
                "description": "负责高可用微服务架构设计与迭代",
                "company_size": "1000-4999人",
                "industry": "互联网",
                "benefits": ["双休", "年终奖"]
            },
            {
                "id": "chr_nontech_002",
                "title": "高级行政主管",
                "company": "示例互娱科技",
                "city": "上海-静安区",
                "salary": "12000-18000元/月",
                "experience": "3-5年",
                "education": "本科",
                "description": "负责日常办公资产与行政后勤管理"
            }
        ]
    }"#;

    const SAMPLE_DETAIL_JSON: &str = r#"{
        "challenge": false,
        "logged_out": false,
        "id": "chr_99001",
        "title": "Golang 服务端研发工程师",
        "company": "示例互娱科技",
        "city": "上海",
        "district": "浦东新区",
        "salary": "2万-3.5万·14薪",
        "experience": "5年以上",
        "education": "硕士及以上",
        "skills": ["Go", "Kubernetes", "gRPC"],
        "description": "负责核心交易网关与分布式调度服务研发。",
        "company_size": "1000-4999人",
        "industry": "互联网",
        "benefits": ["六险一金", "弹性打卡"]
    }"#;

    #[test]
    fn builds_standard_search_and_job_urls() {
        let with_city = search_url(
            &JobQuery {
                keyword: "Go 开发".into(),
                city: Some("上海市".into()),
            },
            3,
        );
        assert_eq!(
            with_city,
            "https://www.chinahr.com/sou/?key=Go%20%E5%BC%80%E5%8F%91&city=%E4%B8%8A%E6%B5%B7&page=3"
        );

        let without_city = search_url(
            &JobQuery {
                keyword: "Rust".into(),
                city: None,
            },
            0,
        );
        assert_eq!(without_city, "https://www.chinahr.com/sou/?key=Rust&page=1");

        assert_eq!(
            job_url(&SourceJobId("chr_99001".into())),
            "https://www.chinahr.com/job/chr_99001.html"
        );
    }

    #[test]
    fn parses_search_payload_and_filters_non_tech_roles() {
        let (jobs, has_more) = parse_search_payload(SAMPLE_SEARCH_JSON).unwrap();
        assert!(!has_more);
        assert_eq!(jobs.len(), 1);

        let item = &jobs[0];
        assert_eq!(item.id, "chinahr:chr_99001");
        assert_eq!(item.job.source, SourceId("chinahr".into()));
        assert_eq!(item.job.city, "上海");
        assert_eq!(item.job.district.as_deref(), Some("浦东新区"));
        assert_eq!(
            item.job.salary,
            Some(SalaryRange {
                min: 20_000,
                max: 35_000,
                months: 14,
            })
        );
        assert_eq!(item.job.min_years, Some(5));
        assert_eq!(item.job.education, Education::Master);
        assert_eq!(item.job.url, "https://www.chinahr.com/job/chr_99001.html");
        assert_eq!(
            item.dedup_key,
            job_dedup_key("示例互娱科技", "Golang 服务端研发工程师", "上海")
        );
    }

    #[test]
    fn detects_challenge_and_logged_out() {
        assert!(matches!(
            parse_search_payload(r#"{"challenge": true}"#),
            Err(SourceError::NeedsUserAction)
        ));
        assert!(matches!(
            parse_search_payload(r#"{"logged_out": true}"#),
            Err(SourceError::NotLoggedIn)
        ));
        assert!(matches!(
            parse_detail_payload(&SourceJobId("x".into()), r#"{"challenge": true}"#),
            Err(SourceError::NeedsUserAction)
        ));
        assert!(matches!(
            parse_detail_payload(&SourceJobId("x".into()), r#"{"logged_out": true}"#),
            Err(SourceError::NotLoggedIn)
        ));
    }

    #[tokio::test]
    async fn source_search_detail_and_session_work() {
        let browser = Arc::new(FakeBrowser::returning(SAMPLE_SEARCH_JSON));
        let throttle = RequestThrottle::new(ThrottleConfig {
            min_interval_ms: 0,
            max_daily_requests: 5,
        });
        let source = ChinaHrSource::new(browser.clone(), throttle);

        let (stored, has_more) = source
            .search_stored(
                &JobQuery {
                    keyword: "Go".into(),
                    city: Some("上海".into()),
                },
                1,
            )
            .await
            .unwrap();
        assert!(!has_more);
        assert_eq!(stored.len(), 1);
        assert!(browser.last_url().unwrap().contains("chinahr.com/sou/"));

        let detail_browser = Arc::new(FakeBrowser::returning(SAMPLE_DETAIL_JSON));
        let detail_source = ChinaHrSource::new(
            detail_browser,
            RequestThrottle::new(ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 5,
            }),
        );
        let detail = detail_source
            .detail(&SourceJobId("chr_99001".into()))
            .await
            .unwrap();
        assert_eq!(detail.title, "Golang 服务端研发工程师");
        assert!(detail.description.contains("分布式调度"));

        let logged_out_browser = Arc::new(FakeBrowser::returning(r#"{"logged_out": true}"#));
        let logged_out_source = ChinaHrSource::new(
            logged_out_browser,
            RequestThrottle::new(ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 5,
            }),
        );
        assert_eq!(
            logged_out_source.session().await.unwrap(),
            SessionStatus::LoggedOut
        );
    }

    #[tokio::test]
    async fn source_propagates_challenge_logged_out_and_throttle() {
        let q = JobQuery {
            keyword: "Go".into(),
            city: None,
        };

        let challenge_src = ChinaHrSource::new(
            Arc::new(FakeBrowser::returning(r#"{"challenge": true}"#)),
            RequestThrottle::new(ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 10,
            }),
        );
        assert!(matches!(
            challenge_src.search(&q, 1).await,
            Err(SourceError::NeedsUserAction)
        ));
        assert!(matches!(
            challenge_src.session().await,
            Err(SourceError::NeedsUserAction)
        ));

        let logged_out_src = ChinaHrSource::new(
            Arc::new(FakeBrowser::returning(r#"{"logged_out": true}"#)),
            RequestThrottle::new(ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 1,
            }),
        );
        assert!(matches!(
            logged_out_src.search(&q, 1).await,
            Err(SourceError::NotLoggedIn)
        ));
        // 配额已用尽，第二次请求应返回 Throttled
        assert!(matches!(
            logged_out_src.search(&q, 2).await,
            Err(SourceError::Throttled)
        ));
    }
}
