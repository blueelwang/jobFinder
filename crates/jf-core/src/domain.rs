//! 领域模型（初版，随各模块 SPEC 细化）。

use serde::{Deserialize, Serialize};

/// 招聘平台标识，如 `"boss"`、`"chinahr"`。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceId(pub String);

/// 职位在来源平台内的 id。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceJobId(pub String);

/// 月薪区间，单位：元。`months` 为年薪月数（如 13、14 薪）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SalaryRange {
    pub min: u32,
    pub max: u32,
    pub months: u8,
}

impl SalaryRange {
    /// 两个区间重合部分占 `self` 区间的比例，范围 0.0–1.0。
    pub fn overlap_ratio(&self, other: &SalaryRange) -> f64 {
        let lo = self.min.max(other.min);
        let hi = self.max.min(other.max);
        if hi < lo {
            return 0.0;
        }
        let width = self.max.saturating_sub(self.min);
        if width == 0 {
            // 单点区间：落在对方区间内即完全重合
            return 1.0;
        }
        f64::from(hi - lo) / f64::from(width)
    }
}

/// 学历，按高低排序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Education {
    Any,
    College,
    Bachelor,
    Master,
    Doctor,
}

/// 职位（来自某个招聘平台）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub source: SourceId,
    pub source_job_id: SourceJobId,
    pub title: String,
    pub company: String,
    pub city: String,
    pub district: Option<String>,
    pub salary: Option<SalaryRange>,
    /// 当无法解析为数字区间时的薪资说明（如「平台加密，见原站」或「薪资面议」）。
    #[serde(default)]
    pub salary_note: Option<String>,
    /// 要求的最低工作年限；`None` 表示不限。
    pub min_years: Option<u8>,
    pub education: Education,
    pub skills: Vec<String>,
    pub description: String,
    pub url: String,
}

/// 结构化简历（初版仅包含匹配所需字段）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResumeData {
    pub name: Option<String>,
    pub years_of_experience: u8,
    pub education: Option<Education>,
    pub skills: Vec<String>,
    pub titles: Vec<String>,
}

/// 求职偏好（PRD PF-3）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Preferences {
    pub keywords: Vec<String>,
    pub cities: Vec<String>,
    pub salary: Option<SalaryRange>,
}
