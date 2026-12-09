//! 简历档案、求职偏好与技术类岗位判定（PRD 2、4.0，SPEC-profile）。

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};

use crate::CoreResult;
use crate::domain::{Education, Preferences, ResumeData};

fn de_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn de_years_of_experience<'de, D>(deserializer: D) -> Result<u8, D::Error>
where
    D: Deserializer<'de>,
{
    struct YearsVisitor;

    impl<'de> de::Visitor<'de> for YearsVisitor {
        type Value = u8;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an integer, float, string containing years, or null")
        }

        fn visit_unit<E: de::Error>(self) -> Result<u8, E> {
            Ok(0)
        }

        fn visit_none<E: de::Error>(self) -> Result<u8, E> {
            Ok(0)
        }

        fn visit_u64<E: de::Error>(self, v: u64) -> Result<u8, E> {
            Ok(u8::try_from(v.min(60)).unwrap_or(60))
        }

        fn visit_i64<E: de::Error>(self, v: i64) -> Result<u8, E> {
            if v <= 0 {
                Ok(0)
            } else {
                Ok(u8::try_from(v.min(60)).unwrap_or(60))
            }
        }

        fn visit_f64<E: de::Error>(self, v: f64) -> Result<u8, E> {
            if !v.is_finite() || v <= 0.0 {
                Ok(0)
            } else {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Ok((v.round() as u64).min(60) as u8)
            }
        }

        fn visit_str<E: de::Error>(self, s: &str) -> Result<u8, E> {
            let digits: String = s
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(char::is_ascii_digit)
                .collect();
            if digits.is_empty() {
                Ok(0)
            } else {
                Ok(digits.parse::<u64>().unwrap_or(0).min(60) as u8)
            }
        }
    }

    deserializer.deserialize_any(YearsVisitor)
}

fn parse_education_str(raw: &str) -> Option<Education> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == "null" || lower == "none" || lower == "unknown" {
        return None;
    }
    if lower == "doctor" || lower == "phd" || lower == "ph.d" || raw.contains("博士") {
        return Some(Education::Doctor);
    }
    if lower == "master" || raw.contains("硕士") || raw.contains("研究生") {
        return Some(Education::Master);
    }
    if lower == "bachelor" || raw.contains("本科") || raw.contains("学士") || raw.contains("统招本")
    {
        return Some(Education::Bachelor);
    }
    if lower == "college" || lower == "associate" || raw.contains("大专") || raw.contains("专科")
    {
        return Some(Education::College);
    }
    if lower == "any" || raw.contains("不限") || raw.contains("高中") || raw.contains("中专")
    {
        return Some(Education::Any);
    }
    None
}

fn de_opt_education<'de, D>(deserializer: D) -> Result<Option<Education>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(raw.as_deref().and_then(parse_education_str))
}

fn de_education<'de, D>(deserializer: D) -> Result<Education, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(de_opt_education(deserializer)?.unwrap_or(Education::Any))
}

/// 简历文本来源类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResumeFormat {
    Pdf,
    Docx,
    Markdown,
    PlainText,
}

impl ResumeFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Markdown => "markdown",
            Self::PlainText => "plain_text",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "pdf" => Self::Pdf,
            "docx" => Self::Docx,
            "markdown" => Self::Markdown,
            _ => Self::PlainText,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkExperience {
    #[serde(default, deserialize_with = "de_null_default")]
    pub company: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub title: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub period: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub highlights: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectExperience {
    #[serde(default, deserialize_with = "de_null_default")]
    pub name: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub role: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub tech_stack: Vec<String>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub summary: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub outcomes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EducationEntry {
    #[serde(default, deserialize_with = "de_null_default")]
    pub school: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub major: String,
    #[serde(default = "default_education_any", deserialize_with = "de_education")]
    pub degree: Education,
    #[serde(default, deserialize_with = "de_null_default")]
    pub period: String,
}

fn default_education_any() -> Education {
    Education::Any
}

/// 完整结构化简历档案（PRD PF-2）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuredResume {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default, deserialize_with = "de_years_of_experience")]
    pub years_of_experience: u8,
    #[serde(default, deserialize_with = "de_opt_education")]
    pub education: Option<Education>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub target_titles: Vec<String>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub skills: Vec<String>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub work_experiences: Vec<WorkExperience>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub projects: Vec<ProjectExperience>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub educations: Vec<EducationEntry>,
}

impl StructuredResume {
    /// 转换为匹配算法使用的轻量 `ResumeData`。
    pub fn to_matching_data(&self) -> ResumeData {
        ResumeData {
            name: self.name.clone(),
            years_of_experience: self.years_of_experience,
            education: self.education,
            skills: self.skills.clone(),
            titles: self.target_titles.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeVersion {
    pub id: String,
    pub profile_id: String,
    pub file_name: Option<String>,
    pub format: ResumeFormat,
    pub raw_text: String,
    pub structured: StructuredResume,
    pub redact_pii: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 扩展求职偏好（PRD PF-3）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UserPreferences {
    #[serde(default)]
    pub keywords: Vec<String>,
    /// 技术类方向（如 后端 / 前端 / 客户端 / 算法 / 测试 / 运维 / 安全 / 数据）
    #[serde(default)]
    pub tech_categories: Vec<String>,
    #[serde(default)]
    pub cities: Vec<String>,
    pub salary_min: Option<u32>,
    pub salary_max: Option<u32>,
    pub min_years: Option<u8>,
    pub education: Option<Education>,
    #[serde(default)]
    pub company_sizes: Vec<String>,
    #[serde(default)]
    pub industries: Vec<String>,
    /// 发给 AI 前是否自动脱敏（默认开启，PRD PF-5）
    #[serde(default = "default_true")]
    pub redact_pii: bool,
}

fn default_true() -> bool {
    true
}

impl UserPreferences {
    pub fn to_matching_prefs(&self) -> Preferences {
        let salary = match (self.salary_min, self.salary_max) {
            (Some(min), Some(max)) => Some(crate::domain::SalaryRange {
                min,
                max: max.max(min),
                months: 12,
            }),
            (Some(min), None) => Some(crate::domain::SalaryRange {
                min,
                max: min.saturating_mul(2),
                months: 12,
            }),
            (None, Some(max)) => Some(crate::domain::SalaryRange {
                min: 0,
                max,
                months: 12,
            }),
            (None, None) => None,
        };
        Preferences {
            keywords: self.keywords.clone(),
            cities: self.cities.clone(),
            salary,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub name: String,
    pub current_resume: Option<ResumeVersion>,
    pub preferences: UserPreferences,
    pub updated_at: i64,
}

pub trait ProfileRepository: Send + Sync {
    fn get_default(&self) -> CoreResult<UserProfile>;
    fn save_resume(&self, resume: &ResumeVersion) -> CoreResult<()>;
    fn list_resumes(&self, profile_id: &str) -> CoreResult<Vec<ResumeVersion>>;
    fn save_preferences(&self, profile_id: &str, prefs: &UserPreferences) -> CoreResult<()>;
}

const TECH_POSITIVE_KEYWORDS: &[&str] = &[
    "开发",
    "研发",
    "工程师",
    "架构",
    "前端",
    "后端",
    "全栈",
    "客户端",
    "测试",
    "测开",
    "运维",
    "devops",
    "sre",
    "算法",
    "机器学习",
    "深度学习",
    "大模型",
    "llm",
    "数据开发",
    "数仓",
    "数据分析",
    "安全",
    "嵌入式",
    "固件",
    "rust",
    "java",
    "golang",
    "go语言",
    "python",
    "c++",
    "typescript",
    "javascript",
    "react",
    "vue",
    "ios",
    "android",
    "flutter",
    "kubernetes",
    "k8s",
    "dba",
    "技术总监",
    "技术经理",
    "cto",
    "软件",
    "程序员",
    "engineer",
    "developer",
    "architect",
];

const NON_TECH_NEGATIVE_TITLES: &[&str] = &[
    "销售",
    "客服",
    "人力",
    "hr",
    "招聘",
    "行政",
    "财务",
    "会计",
    "出纳",
    "法务",
    "市场",
    "推广",
    "新媒体",
    "文案",
    "主播",
    "电销",
    "商务",
    "bd",
    "平面设计",
    "美工",
    "产品运营",
    "用户运营",
    "内容运营",
    "活动运营",
    "产品经理",
];

/// 首期仅支持技术类岗位判定（PRD 第 2 节）。
///
/// 对标题明确的纯非技术岗位（含“技术产品经理”）过滤掉；
/// 其余按标题与 JD 关键词综合判定。
pub fn is_tech_role(title: &str, description: &str) -> bool {
    let t = title.to_lowercase();
    if NON_TECH_NEGATIVE_TITLES.iter().any(|kw| t.contains(kw)) {
        return false;
    }
    if TECH_POSITIVE_KEYWORDS.iter().any(|kw| t.contains(kw)) {
        return true;
    }
    let d = description.to_lowercase();
    let hits = TECH_POSITIVE_KEYWORDS
        .iter()
        .filter(|kw| d.contains(*kw))
        .count();
    hits >= 2
}

/// 跨平台去重键：`norm(company)|norm(title)|norm(city)`（ARCHITECTURE 第 7.2 节）。
pub fn job_dedup_key(company: &str, title: &str, city: &str) -> String {
    fn norm(s: &str) -> String {
        s.chars()
            .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
            .flat_map(char::to_lowercase)
            .collect()
    }
    format!("{}|{}|{}", norm(company), norm(title), norm(city))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tech_role_filter_matches_prd_scope() {
        assert!(is_tech_role("高级 Rust 后端开发工程师", ""));
        assert!(is_tech_role("测试开发专家", ""));
        assert!(is_tech_role("大模型算法工程师", ""));
        assert!(!is_tech_role(
            "技术产品经理",
            "熟悉 Java 后端开发与 Kubernetes"
        ));
        assert!(!is_tech_role("用户运营经理", ""));
        assert!(!is_tech_role("大客户销售", ""));
        assert!(is_tech_role(
            "研发专家",
            "负责 Go 和 Kubernetes 服务架构设计"
        ));
    }

    #[test]
    fn dedup_key_normalizes_whitespace_case_and_punctuation() {
        let a = job_dedup_key("字节跳动 (ByteDance)", "Rust 后端-工程师", "北京");
        let b = job_dedup_key("字节跳动ByteDance", "rust后端工程师", " 北京 ");
        assert_eq!(a, b);
    }
}
