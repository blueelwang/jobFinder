//! BOSS 直聘平台适配器（PRD 4.2，ARCHITECTURE 第 7 节）。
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

pub const SOURCE_ID: &str = "boss";
pub const LOGIN_URL: &str = "https://www.zhipin.com/web/user/";
pub const SESSION_CHECK_URL: &str = "https://www.zhipin.com/web/geek/job";

/// 检查 BOSS 直聘当前 WebView 登录态的只读脚本。
pub const SESSION_CHECK_SCRIPT: &str = r##"(() => {
  const href = location.href || "";
  const bodyText = (document.body && document.body.innerText) || "";
  if (
    /verify-slider|security-check|captcha/i.test(href) ||
    document.querySelector(".verify-slider, .geetest_panel, #nc_1_n1z, .security-check") ||
    (/安全验证|行为验证|滑动验证/.test(bodyText) && !document.querySelector(".job-card-wrapper, .nav-figure"))
  ) {
    return JSON.stringify({ challenge: true });
  }
  if (
    /\/web\/user\//i.test(href) ||
    document.querySelector(".login-entry-page, .btn-sign-switch, .header-login-btn")
  ) {
    return JSON.stringify({ logged_in: false, logged_out: true });
  }
  const hasUser = Boolean(
    document.querySelector(".nav-figure, .user-nav .link-scan, [ka='header-username']")
  );
  return JSON.stringify({ logged_in: hasUser, logged_out: !hasUser });
})()"##;

/// 抽取 BOSS 直聘搜索页已渲染职位卡片的只读前端脚本。
pub const SEARCH_EXTRACT_SCRIPT: &str = r##"(() => {
  const href = location.href || "";
  const bodyText = (document.body && document.body.innerText) || "";
  if (
    /verify-slider|security-check|captcha/i.test(href) ||
    document.querySelector(".verify-slider, .geetest_panel, #nc_1_n1z, .security-check") ||
    (/安全验证|行为验证|滑动验证/.test(bodyText) && !document.querySelector(".job-card-wrapper"))
  ) {
    return JSON.stringify({ challenge: true });
  }
  const cards = Array.from(document.querySelectorAll(".job-card-wrapper, .job-card-box, .search-job-result li.job-card-box"));
  if (cards.length === 0 && /\/web\/user\//i.test(href)) {
    return JSON.stringify({ logged_out: true });
  }
  const jobs = cards.map((card) => {
    const link = card.querySelector("a.job-card-left, a.job-name, a[href*='/job_detail/']");
    const rawHref = link ? (link.getAttribute("href") || "") : "";
    const idMatch = rawHref.match(/job_detail\/([^./?]+)/);
    const id = idMatch ? idMatch[1] : (card.getAttribute("data-jobid") || "");
    const titleEl = card.querySelector("a.job-name, .job-name");
    let title = "";
    if (titleEl) {
      const clone = titleEl.cloneNode(true);
      clone.querySelectorAll(".job-salary, .salary").forEach((n) => n.remove());
      title = (clone.textContent || "").trim();
    }
    const company = (card.querySelector(".company-name a, .company-name, .boss-name")?.textContent || "").trim();
    const area = (card.querySelector(".job-area, .company-location")?.textContent || "").trim();
    const salary = (card.querySelector(".job-salary, .salary")?.textContent || "").trim();
    const tagNodes = Array.from(card.querySelectorAll(".job-info .tag-list li, .job-card-left .tag-list li, .tag-list li"));
    const experience = (tagNodes[0]?.textContent || "").trim();
    const education = (tagNodes[1]?.textContent || "").trim();
    const skills = Array.from(new Set(
      Array.from(card.querySelectorAll(".job-card-footer .tag-list li"))
        .map((el) => (el.textContent || "").trim())
        .filter((t) => t && t !== company && t !== area && t !== experience && t !== education)
    ));
    const companyTags = Array.from(card.querySelectorAll(".company-tag-list li"))
      .map((el) => (el.textContent || "").trim())
      .filter(Boolean);
    const benefitsText = (card.querySelector(".info-desc")?.textContent || "").trim();
    const benefits = Array.from(new Set(benefitsText ? benefitsText.split(/[，,、\s]+/).filter(Boolean) : []));
    const hrName = (card.querySelector(".info-public")?.textContent || "").trim() || null;
    const hrActive = (card.querySelector(".boss-online-tag, .boss-active-time")?.textContent || "").trim() || null;
    return {
      id,
      title,
      company,
      city: area,
      salary,
      experience,
      education,
      skills,
      description: "",
      industry: companyTags[0] || null,
      financing_stage: companyTags[1] || null,
      company_size: companyTags[2] || null,
      hr_name: hrName,
      hr_active: hrActive,
      benefits,
      url: rawHref
    };
  }).filter((item) => item.id && item.title);
  const nextBtn = document.querySelector(".options-pages a.next, .pagination-area .ui-icon-arrow-right");
  const hasMore = Boolean((nextBtn && !nextBtn.classList.contains("disabled")) || jobs.length >= 10);
  return JSON.stringify({ challenge: false, logged_out: false, has_more: hasMore, jobs });
})()"##;

/// 抽取 BOSS 直聘职位详情页已渲染内容的只读前端脚本。
pub const DETAIL_EXTRACT_SCRIPT: &str = r##"(() => {
  const href = location.href || "";
  const bodyText = (document.body && document.body.innerText) || "";
  if (
    /verify-slider|security-check|captcha/i.test(href) ||
    document.querySelector(".verify-slider, .geetest_panel, #nc_1_n1z, .security-check") ||
    (/安全验证|行为验证|滑动验证/.test(bodyText) && !document.querySelector(".job-sec-text, .job-banner"))
  ) {
    return JSON.stringify({ challenge: true });
  }
  const descEl = document.querySelector(".job-detail-section .job-sec-text, .job-sec-text, .job-detail-body .desc, .detail-content .text");
  const description = ((descEl && (descEl.innerText || descEl.textContent)) || "").trim();
  const titleEl = document.querySelector(".job-banner .name h1, .info-primary .name h1, .job-detail-box .job-name, h1");
  const title = (titleEl?.textContent || "").trim();
  if (!description && !title && /\/web\/user\//i.test(href)) {
    return JSON.stringify({ logged_out: true });
  }
  const idMatch = href.match(/job_detail\/([^./?]+)/);
  const id = idMatch ? idMatch[1] : "";
  const salary = (document.querySelector(".job-banner .salary, .info-primary .salary, .job-detail-box .job-salary")?.textContent || "").trim();
  const city = (document.querySelector(".text-city, .job-banner .text-desc")?.textContent || "").trim();
  const experience = (document.querySelector(".text-experiece, .text-experience")?.textContent || "").trim();
  const education = (document.querySelector(".text-degree")?.textContent || "").trim();
  const companyEl = document.querySelector(
    ".sider-company .company-info a[title], .sider-company a[ka*='company'], .sider-company .company-info a, .job-detail-company .company-name, .company-info a[ka*='company']"
  );
  let company = ((companyEl && (companyEl.getAttribute("title") || companyEl.textContent)) || "").trim();
  if (company && (company === title || (title && company.includes(title) && (company.includes("\n") || (salary && company.includes(salary)))))) {
    company = "";
  }
  const skills = Array.from(new Set(
    Array.from(document.querySelectorAll(".job-keyword-list li, .job-detail-section .tag-list li"))
      .map((el) => (el.textContent || "").trim())
      .filter(Boolean)
  ));
  const benefits = Array.from(new Set(
    Array.from(document.querySelectorAll(".job-tags span"))
      .map((el) => (el.textContent || "").trim())
      .filter(Boolean)
  ));
  const hrActive = (document.querySelector(".boss-active-time, .boss-online-tag")?.textContent || "").trim() || null;
  const hrNameEl = document.querySelector(".job-boss-info .name");
  let hrName = null;
  if (hrNameEl) {
    const clone = hrNameEl.cloneNode(true);
    clone.querySelectorAll(".boss-active-time, .boss-online-tag, i").forEach((n) => n.remove());
    hrName = (clone.textContent || "").trim() || null;
  }
  const companySize = (document.querySelector(".sider-company .icon-scale")?.parentElement?.textContent || "").trim() || null;
  const financingStage = (document.querySelector(".sider-company .icon-stage")?.parentElement?.textContent || "").trim() || null;
  const industry = (document.querySelector(".sider-company .icon-industry")?.parentElement?.textContent || "").trim() || null;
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
    hr_name: hrName,
    hr_active: hrActive,
    benefits,
    url: href
  });
})()"##;

/// 生成 BOSS 直聘标准网页搜索 URL。
pub fn search_url(query: &JobQuery, page: u32) -> String {
    let page = page.max(1);
    let encoded_kw = encode_url_component(query.keyword.trim());
    let city_code = query
        .city
        .as_deref()
        .map(boss_city_code)
        .unwrap_or("100010000");
    format!("https://www.zhipin.com/web/geek/job?query={encoded_kw}&city={city_code}&page={page}")
}

/// 生成 BOSS 直聘原平台职位详情页 URL。
pub fn job_url(id: &SourceJobId) -> String {
    format!("https://www.zhipin.com/job_detail/{}.html", id.0)
}

fn boss_city_code(city: &str) -> &'static str {
    let normalized = city.trim().trim_end_matches('市');
    match normalized {
        "北京" => "101010100",
        "上海" => "101020100",
        "天津" => "101030100",
        "重庆" => "101040100",
        "广州" => "101280100",
        "深圳" => "101280600",
        "杭州" => "101210100",
        "成都" => "101270100",
        "南京" => "101190100",
        "武汉" => "101200100",
        "西安" => "101110100",
        "苏州" => "101190400",
        "厦门" => "101230200",
        "长沙" => "101250100",
        "郑州" => "101180100",
        "合肥" => "101220100",
        "青岛" => "101120200",
        "大连" => "101070200",
        "宁波" => "101210400",
        "福州" => "101230100",
        "无锡" => "101190200",
        "济南" => "101120100",
        "珠海" => "101280700",
        _ => "100010000",
    }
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
    jobs: Vec<RawBossJob>,
}

#[derive(Debug, Default, Deserialize)]
struct RawDetailEnvelope {
    #[serde(default)]
    challenge: bool,
    #[serde(default, alias = "loggedOut")]
    logged_out: bool,
    #[serde(default)]
    job: Option<RawBossJob>,
    #[serde(flatten)]
    flat: RawBossJob,
}

#[derive(Debug, Default, Deserialize)]
struct RawBossJob {
    #[serde(
        default,
        alias = "source_job_id",
        alias = "encryptJobId",
        alias = "job_id"
    )]
    id: String,
    #[serde(default, alias = "job_name", alias = "jobName")]
    title: String,
    #[serde(default, alias = "company_name", alias = "brandName")]
    company: String,
    #[serde(default, alias = "cityName")]
    city: String,
    #[serde(default, alias = "areaDistrict")]
    district: Option<String>,
    #[serde(default, alias = "salary_raw", alias = "salaryDesc")]
    salary: String,
    #[serde(default, alias = "min_years_raw", alias = "jobExperience")]
    experience: String,
    #[serde(default, alias = "degree", alias = "jobDegree")]
    education: String,
    #[serde(default, alias = "tags", alias = "labels")]
    skills: Vec<String>,
    #[serde(default, alias = "desc", alias = "jd")]
    description: String,
    #[serde(default, alias = "companySize", alias = "brandScaleName")]
    company_size: Option<String>,
    #[serde(default, alias = "financingStage", alias = "brandStageName")]
    financing_stage: Option<String>,
    #[serde(default, alias = "brandIndustry")]
    industry: Option<String>,
    #[serde(default, alias = "hrName", alias = "bossName")]
    hr_name: Option<String>,
    #[serde(default, alias = "hrActive", alias = "activeTimeDesc")]
    hr_active: Option<String>,
    #[serde(default, alias = "welfareList")]
    benefits: Vec<String>,
    #[serde(default)]
    url: String,
}

/// 解析 BOSS 直聘搜索页抽取脚本输出的 JSON。
///
/// - `challenge: true` -> `SourceError::NeedsUserAction`
/// - `logged_out: true` -> `SourceError::NotLoggedIn`
/// - 自动过滤非技术类岗位（`jf_core::profile::is_tech_role`）
/// - 为每个保留职位计算跨平台 `dedup_key`
pub fn parse_search_payload(raw_json: &str) -> Result<(Vec<StoredJob>, bool), SourceError> {
    let payload: RawSearchPayload = serde_json::from_str(raw_json)
        .map_err(|e| SourceError::Parse(format!("invalid boss search json: {e}")))?;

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

/// 解析 BOSS 直聘职位详情页抽取脚本输出的 JSON。
pub fn parse_detail_payload(id: &SourceJobId, raw_json: &str) -> Result<StoredJob, SourceError> {
    let envelope: RawDetailEnvelope = serde_json::from_str(raw_json)
        .map_err(|e| SourceError::Parse(format!("invalid boss detail json: {e}")))?;

    if envelope.challenge {
        return Err(SourceError::NeedsUserAction);
    }
    if envelope.logged_out {
        return Err(SourceError::NotLoggedIn);
    }

    let raw = envelope.job.unwrap_or(envelope.flat);
    if raw.title.trim().is_empty() {
        return Err(SourceError::Parse(
            "boss detail payload missing job title".into(),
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
            .split('·')
            .next()
            .unwrap_or(trimmed_city)
            .trim()
            .to_string();
        return (city, Some(d.trim().to_string()));
    }

    if let Some((city, rest)) = trimmed_city.split_once('·') {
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
    } else if trimmed.starts_with('/') {
        format!("https://www.zhipin.com{trimmed}")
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

fn contains_pua(s: &str) -> bool {
    s.chars().any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c))
}

/// 清理可能混入标题中的 BOSS 私有区加密薪资字符（如 `Go\u{E032}\u{E030}-\u{E033}\u{E035}K`）。
fn sanitize_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(pua_idx) = trimmed
        .char_indices()
        .find(|&(_, c)| ('\u{E000}'..='\u{F8FF}').contains(&c))
        .map(|(i, _)| i)
    {
        return trimmed[..pua_idx].trim().to_string();
    }
    trimmed.to_string()
}

/// 判断公司名是否是把职位标题+薪资误抓进来的异常值。
pub fn is_suspicious_company(company: &str, title: &str) -> bool {
    let c = company.trim();
    if c.is_empty() {
        return true;
    }
    let t = title.trim();
    if !t.is_empty() {
        if c == t {
            return true;
        }
        if c.starts_with(t) && (c.contains('\n') || c.contains("K") || c.contains("k") || c.contains("薪")) {
            return true;
        }
    }
    false
}

/// 清理 HR 姓名中混入的活跃度后缀（如 `"缪先生 刚刚活跃"` + `"刚刚活跃"` -> `"缪先生"`）。
fn clean_hr_name(hr_name: Option<String>, hr_active: Option<&str>) -> Option<String> {
    let raw = normalize_optional_text(hr_name)?;
    let Some(active) = hr_active.map(str::trim).filter(|s| !s.is_empty()) else {
        return Some(raw);
    };
    let cleaned = raw.replace(active, "").trim().to_string();
    if cleaned.is_empty() {
        Some(raw)
    } else {
        Some(cleaned)
    }
}

fn dedup_preserve_order(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn build_stored_job(source_job_id: SourceJobId, raw: RawBossJob, fetched_at: i64) -> StoredJob {
    let title = sanitize_title(&raw.title);
    let raw_company = raw.company.trim().to_string();
    let company = if is_suspicious_company(&raw_company, &title) {
        String::new()
    } else {
        raw_company
    };
    let raw_city_trimmed = raw.city.trim().to_string();
    let (city, district) = split_city_and_district(&raw.city, raw.district);
    let salary = parse_salary(&raw.salary);
    let salary_note = if salary.is_some() {
        None
    } else if contains_pua(&raw.salary) {
        Some("平台加密，见原站".to_string())
    } else if raw.salary.contains("面议") {
        Some("薪资面议".to_string())
    } else {
        let s = raw.salary.trim();
        if s.is_empty() {
            None
        } else {
            Some(s.to_string())
        }
    };
    let min_years = parse_min_years(&raw.experience);
    let education = parse_education(&raw.education);
    let skills: Vec<String> = dedup_preserve_order(
        raw.skills
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != &company && s != &raw_city_trimmed && s != &city),
    );
    let benefits: Vec<String> = dedup_preserve_order(raw.benefits);
    let hr_active = normalize_optional_text(raw.hr_active);
    let hr_name = clean_hr_name(raw.hr_name, hr_active.as_deref());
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
        salary_note,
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
        hr_name,
        hr_active,
        benefits,
        dedup_key,
        fetched_at,
    }
}

/// BOSS 直聘职位源适配器。
pub struct BossZhipinSource {
    browser: Arc<dyn BrowserPort>,
    throttle: RequestThrottle,
}

impl BossZhipinSource {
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

    /// 获取单个职位详情并返回 `StoredJob`（优先复用搜索卡片带 `securityId` 的完整链接）。
    pub async fn detail_stored(&self, id: &SourceJobId) -> Result<StoredJob, SourceError> {
        self.detail_stored_with_url(id, None).await
    }

    pub async fn detail_stored_with_url(
        &self,
        id: &SourceJobId,
        url_override: Option<&str>,
    ) -> Result<StoredJob, SourceError> {
        self.throttle.acquire().await?;
        let url = url_override
            .map(str::trim)
            .filter(|u| u.starts_with("https://"))
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| job_url(id));
        let raw = self
            .browser
            .load_and_extract(&url, DETAIL_EXTRACT_SCRIPT)
            .await?;
        parse_detail_payload(id, &raw)
    }
}

#[async_trait]
impl JobSource for BossZhipinSource {
    fn id(&self) -> SourceId {
        SourceId(SOURCE_ID.into())
    }

    async fn session(&self) -> Result<SessionStatus, SourceError> {
        let raw = self
            .browser
            .load_and_extract(SESSION_CHECK_URL, SESSION_CHECK_SCRIPT)
            .await?;
        let payload: RawSessionPayload = serde_json::from_str(&raw)
            .map_err(|e| SourceError::Parse(format!("invalid boss session json: {e}")))?;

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
        "has_more": true,
        "jobs": [
            {
                "id": "boss_rust_001",
                "title": "高级 Rust 后端开发工程师",
                "company": "示例云科技",
                "city": "北京·海淀区·中关村",
                "salary": "30-50K·15薪",
                "experience": "3-5年",
                "education": "本科",
                "skills": ["Rust", "Tokio", "Kubernetes"],
                "description": "负责高并发分布式存储核心模块研发",
                "company_size": "500-999人",
                "financing_stage": "C轮",
                "industry": "云计算",
                "hr_name": "李女士",
                "hr_active": "刚刚活跃",
                "benefits": ["五险一金", "补充医疗"]
            },
            {
                "id": "boss_nontech_002",
                "title": "大客户销售经理",
                "company": "示例云科技",
                "city": "北京·朝阳区",
                "salary": "15-25K",
                "experience": "3-5年",
                "education": "大专",
                "skills": ["B2B销售"],
                "description": "负责大客户拓展与商务谈判"
            },
            {
                "id": "boss_pm_003",
                "title": "技术产品经理",
                "company": "示例云科技",
                "city": "北京·海淀区",
                "salary": "25-40K",
                "experience": "5年以上",
                "education": "本科",
                "skills": ["Java", "Kubernetes"],
                "description": "负责云原生平台产品规划，熟悉 Java 后端开发和 Kubernetes"
            }
        ]
    }"#;

    const SAMPLE_DETAIL_JSON: &str = r#"{
        "challenge": false,
        "logged_out": false,
        "id": "boss_rust_001",
        "title": "高级 Rust 后端开发工程师",
        "company": "示例云科技",
        "city": "北京",
        "district": "海淀区",
        "salary": "30-50K·15薪",
        "experience": "3-5年",
        "education": "本科及以上",
        "skills": ["Rust", "Tokio", "SQLite"],
        "description": "1. 负责核心引擎架构设计与实现；2. 熟悉 Rust 异步生态与性能优化。",
        "company_size": "500-999人",
        "financing_stage": "C轮",
        "industry": "云计算",
        "hr_name": "李女士",
        "hr_active": "今日活跃",
        "benefits": ["弹性工作", "定期体检"]
    }"#;

    #[test]
    fn builds_standard_search_and_job_urls() {
        let url = search_url(
            &JobQuery {
                keyword: "Rust 后端".into(),
                city: Some("北京市".into()),
            },
            2,
        );
        assert_eq!(
            url,
            "https://www.zhipin.com/web/geek/job?query=Rust%20%E5%90%8E%E7%AB%AF&city=101010100&page=2"
        );
        assert_eq!(
            job_url(&SourceJobId("abc123".into())),
            "https://www.zhipin.com/job_detail/abc123.html"
        );
    }

    #[test]
    fn parses_search_payload_and_filters_non_tech_roles() {
        let (jobs, has_more) = parse_search_payload(SAMPLE_SEARCH_JSON).unwrap();
        assert!(has_more);
        assert_eq!(jobs.len(), 1);

        let item = &jobs[0];
        assert_eq!(item.id, "boss:boss_rust_001");
        assert_eq!(item.job.source, SourceId("boss".into()));
        assert_eq!(item.job.source_job_id, SourceJobId("boss_rust_001".into()));
        assert_eq!(item.job.city, "北京");
        assert_eq!(item.job.district.as_deref(), Some("海淀区·中关村"));
        assert_eq!(
            item.job.salary,
            Some(SalaryRange {
                min: 30_000,
                max: 50_000,
                months: 15,
            })
        );
        assert_eq!(item.job.min_years, Some(3));
        assert_eq!(item.job.education, Education::Bachelor);
        assert_eq!(
            item.job.url,
            "https://www.zhipin.com/job_detail/boss_rust_001.html"
        );
        assert_eq!(
            item.dedup_key,
            job_dedup_key("示例云科技", "高级 Rust 后端开发工程师", "北京")
        );
        assert_eq!(item.company_size.as_deref(), Some("500-999人"));
        assert_eq!(item.hr_name.as_deref(), Some("李女士"));
    }

    #[test]
    fn detects_challenge_and_logged_out_in_search_and_detail() {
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
    async fn source_search_detail_session_and_throttle_work() {
        let browser = Arc::new(FakeBrowser::returning(SAMPLE_SEARCH_JSON));
        let throttle = RequestThrottle::new(ThrottleConfig {
            min_interval_ms: 0,
            max_daily_requests: 1,
        });
        let source = BossZhipinSource::new(browser.clone(), throttle);

        let page = source
            .search(
                &JobQuery {
                    keyword: "Rust".into(),
                    city: Some("北京".into()),
                },
                1,
            )
            .await
            .unwrap();
        assert_eq!(page.jobs.len(), 1);
        assert!(page.has_more);
        assert!(browser.last_url().unwrap().contains("city=101010100"));

        // 第二次请求应触发本地节流上限
        let err = source
            .search(
                &JobQuery {
                    keyword: "Rust".into(),
                    city: None,
                },
                2,
            )
            .await
            .unwrap_err();
        assert!(matches!(err, SourceError::Throttled));

        // 详情解析
        let detail_browser = Arc::new(FakeBrowser::returning(SAMPLE_DETAIL_JSON));
        let detail_source = BossZhipinSource::new(
            detail_browser,
            RequestThrottle::new(ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 10,
            }),
        );
        let detail = detail_source
            .detail(&SourceJobId("boss_rust_001".into()))
            .await
            .unwrap();
        assert_eq!(detail.title, "高级 Rust 后端开发工程师");
        assert!(detail.description.contains("核心引擎"));

        // 会话检查
        let session_browser = Arc::new(FakeBrowser::returning(r#"{"logged_in": true}"#));
        let session_source = BossZhipinSource::new(
            session_browser,
            RequestThrottle::new(ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 10,
            }),
        );
        assert_eq!(
            session_source.session().await.unwrap(),
            SessionStatus::LoggedIn
        );
    }

    #[tokio::test]
    async fn source_propagates_challenge_logged_out_and_parse_error() {
        let fast_throttle = || {
            RequestThrottle::new(ThrottleConfig {
                min_interval_ms: 0,
                max_daily_requests: 10,
            })
        };
        let q = JobQuery {
            keyword: "Rust".into(),
            city: None,
        };

        let challenge_src = BossZhipinSource::new(
            Arc::new(FakeBrowser::returning(r#"{"challenge": true}"#)),
            fast_throttle(),
        );
        assert!(matches!(
            challenge_src.search(&q, 1).await,
            Err(SourceError::NeedsUserAction)
        ));
        assert!(matches!(
            challenge_src.session().await,
            Err(SourceError::NeedsUserAction)
        ));

        let logged_out_src = BossZhipinSource::new(
            Arc::new(FakeBrowser::returning(r#"{"logged_out": true}"#)),
            fast_throttle(),
        );
        assert!(matches!(
            logged_out_src.search(&q, 1).await,
            Err(SourceError::NotLoggedIn)
        ));
        assert_eq!(
            logged_out_src.session().await.unwrap(),
            SessionStatus::LoggedOut
        );

        let bad_json_src = BossZhipinSource::new(
            Arc::new(FakeBrowser::returning("not-json")),
            fast_throttle(),
        );
        assert!(matches!(
            bad_json_src.search(&q, 1).await,
            Err(SourceError::Parse(_))
        ));
    }

    #[test]
    fn sanitizes_pua_salary_in_title_marks_encrypted_salary_and_cleans_skills() {
        let json = r#"{
            "jobs": [{
                "id": "boss-pua-1",
                "title": "Go后端研发工程师\uE032\uE030-\uE033\uE035K",
                "company": "示例科技",
                "city": "北京·海淀区·西二旗",
                "salary": "\uE032\uE030-\uE033\uE035K",
                "experience": "1年以上",
                "education": "本科",
                "skills": ["示例科技", "北京·海淀区·西二旗", "Go", "MySQL"],
                "description": "负责 Go 服务开发"
            }],
            "has_more": true
        }"#;

        let (jobs, has_more) = parse_search_payload(json).unwrap();
        assert!(has_more);
        assert_eq!(jobs.len(), 1);
        let j = &jobs[0].job;
        assert_eq!(j.title, "Go后端研发工程师");
        assert!(j.salary.is_none());
        assert_eq!(j.salary_note.as_deref(), Some("平台加密，见原站"));
        assert_eq!(j.skills, vec!["Go", "MySQL"]);
    }

    #[test]
    fn dedups_benefits_cleans_hr_name_and_rejects_suspicious_company() {
        let json = r#"{
            "id": "boss-detail-clean",
            "title": "python爬虫",
            "company": "python爬虫\n 15-30K",
            "city": "北京",
            "salary": "15-30K",
            "experience": "经验不限",
            "education": "大专及以上",
            "skills": ["Python", "python", "爬虫"],
            "benefits": ["五险一金", "包住", "五险一金", "包住"],
            "hr_name": "缪先生 刚刚活跃",
            "hr_active": "刚刚活跃",
            "description": "负责分布式爬虫开发"
        }"#;
        let stored = parse_detail_payload(&SourceJobId("boss-detail-clean".into()), json).unwrap();
        assert_eq!(stored.job.company, "");
        assert_eq!(stored.job.skills, vec!["Python", "爬虫"]);
        assert_eq!(stored.benefits, vec!["五险一金", "包住"]);
        assert_eq!(stored.hr_name.as_deref(), Some("缪先生"));
        assert_eq!(stored.hr_active.as_deref(), Some("刚刚活跃"));
    }
}
