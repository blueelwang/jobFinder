//! 匹配分（规则粗排，PRD JL-4）。纯函数，便于单测与调参。

use serde::{Deserialize, Serialize};

use crate::domain::{Job, Preferences, ResumeData};

/// 各维度权重，总和不要求为 1（内部会归一化）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Weights {
    pub skills: f64,
    pub keywords: f64,
    pub city: f64,
    pub salary: f64,
    pub experience: f64,
    pub education: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            skills: 35.0,
            keywords: 20.0,
            city: 15.0,
            salary: 15.0,
            experience: 10.0,
            education: 5.0,
        }
    }
}

/// 每个维度 0.0–1.0 的得分，用于"匹配分可解释"（PRD JL-10）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Breakdown {
    pub skills: f64,
    pub keywords: f64,
    pub city: f64,
    pub salary: f64,
    pub experience: f64,
    pub education: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchScore {
    /// 0–100
    pub total: u8,
    pub breakdown: Breakdown,
}

/// 计算职位与简历 / 偏好的匹配分。
pub fn score(job: &Job, resume: &ResumeData, prefs: &Preferences, w: &Weights) -> MatchScore {
    let b = Breakdown {
        skills: skills_score(job, resume),
        keywords: keywords_score(job, prefs),
        city: city_score(job, prefs),
        salary: salary_score(job, prefs),
        experience: experience_score(job, resume),
        education: education_score(job, resume),
    };

    let weight_sum = w.skills + w.keywords + w.city + w.salary + w.experience + w.education;
    let weighted = b.skills * w.skills
        + b.keywords * w.keywords
        + b.city * w.city
        + b.salary * w.salary
        + b.experience * w.experience
        + b.education * w.education;
    let total = if weight_sum > 0.0 {
        (weighted / weight_sum * 100.0).round().clamp(0.0, 100.0) as u8
    } else {
        0
    };

    MatchScore {
        total,
        breakdown: b,
    }
}

fn normalize(s: &str) -> String {
    s.trim().to_lowercase()
}

/// 职位要求的技能中，简历具备的比例。职位未列技能时视为中性（0.5）。
fn skills_score(job: &Job, resume: &ResumeData) -> f64 {
    if job.skills.is_empty() {
        return 0.5;
    }
    let mine: Vec<String> = resume.skills.iter().map(|s| normalize(s)).collect();
    let hit = job
        .skills
        .iter()
        .filter(|s| mine.contains(&normalize(s)))
        .count();
    hit as f64 / job.skills.len() as f64
}

/// 偏好关键词在职位名 / 技能 / JD 中的命中比例。未设置关键词时视为满分。
fn keywords_score(job: &Job, prefs: &Preferences) -> f64 {
    if prefs.keywords.is_empty() {
        return 1.0;
    }
    let haystack = normalize(&format!(
        "{} {} {}",
        job.title,
        job.skills.join(" "),
        job.description
    ));
    let hit = prefs
        .keywords
        .iter()
        .filter(|k| haystack.contains(&normalize(k)))
        .count();
    hit as f64 / prefs.keywords.len() as f64
}

fn city_score(job: &Job, prefs: &Preferences) -> f64 {
    if prefs.cities.is_empty() || prefs.cities.iter().any(|c| c == &job.city) {
        1.0
    } else {
        0.0
    }
}

/// 职位薪资区间与期望区间的重合度；任一方未知时视为中性（0.5）。
fn salary_score(job: &Job, prefs: &Preferences) -> f64 {
    match (&job.salary, &prefs.salary) {
        (Some(job_s), Some(want)) => want.overlap_ratio(job_s),
        _ => 0.5,
    }
}

/// 经验：满足即满分；每差 1 年扣 0.25。
fn experience_score(job: &Job, resume: &ResumeData) -> f64 {
    match job.min_years {
        None => 1.0,
        Some(req) if resume.years_of_experience >= req => 1.0,
        Some(req) => {
            let gap = f64::from(req - resume.years_of_experience);
            (1.0 - gap * 0.25).max(0.0)
        }
    }
}

fn education_score(job: &Job, resume: &ResumeData) -> f64 {
    match resume.education {
        None => 0.5,
        Some(mine) if mine >= job.education => 1.0,
        Some(_) => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Education, SalaryRange, SourceId, SourceJobId};

    fn job() -> Job {
        Job {
            source: SourceId("boss".into()),
            source_job_id: SourceJobId("1".into()),
            title: "Rust 后端工程师".into(),
            company: "示例科技".into(),
            city: "杭州".into(),
            district: None,
            salary: Some(SalaryRange {
                min: 25_000,
                max: 40_000,
                months: 14,
            }),
            min_years: Some(3),
            education: Education::Bachelor,
            skills: vec![
                "Rust".into(),
                "Tokio".into(),
                "PostgreSQL".into(),
                "Kubernetes".into(),
            ],
            description: "负责高并发服务开发".into(),
            url: "https://example.com/job/1".into(),
        }
    }

    fn resume() -> ResumeData {
        ResumeData {
            years_of_experience: 5,
            education: Some(Education::Bachelor),
            skills: vec!["rust".into(), "tokio".into(), "PostgreSQL".into()],
            ..Default::default()
        }
    }

    fn prefs() -> Preferences {
        Preferences {
            keywords: vec!["rust".into()],
            cities: vec!["杭州".into()],
            salary: Some(SalaryRange {
                min: 30_000,
                max: 40_000,
                months: 12,
            }),
        }
    }

    #[test]
    fn strong_match_scores_high() {
        let s = score(&job(), &resume(), &prefs(), &Weights::default());
        assert_eq!(s.breakdown.skills, 0.75); // 3/4，大小写不敏感
        assert_eq!(s.breakdown.city, 1.0);
        assert_eq!(s.breakdown.salary, 1.0);
        assert!(s.total >= 85, "total = {}", s.total);
    }

    #[test]
    fn wrong_city_and_low_experience_score_lower() {
        let strong = score(&job(), &resume(), &prefs(), &Weights::default());

        let mut r = resume();
        r.years_of_experience = 1;
        let mut p = prefs();
        p.cities = vec!["北京".into()];
        let weak = score(&job(), &r, &p, &Weights::default());

        assert_eq!(weak.breakdown.city, 0.0);
        assert_eq!(weak.breakdown.experience, 0.5);
        assert!(weak.total < strong.total);
    }

    #[test]
    fn unknown_fields_are_neutral() {
        let mut j = job();
        j.skills.clear();
        j.salary = None;
        let s = score(
            &j,
            &ResumeData::default(),
            &Preferences::default(),
            &Weights::default(),
        );
        assert_eq!(s.breakdown.skills, 0.5);
        assert_eq!(s.breakdown.salary, 0.5);
        assert_eq!(s.breakdown.keywords, 1.0);
        assert_eq!(s.breakdown.city, 1.0);
    }

    #[test]
    fn salary_overlap_ratio() {
        let want = SalaryRange {
            min: 20_000,
            max: 30_000,
            months: 12,
        };
        let lower = SalaryRange {
            min: 10_000,
            max: 15_000,
            months: 12,
        };
        let partial = SalaryRange {
            min: 25_000,
            max: 50_000,
            months: 12,
        };
        assert_eq!(want.overlap_ratio(&lower), 0.0);
        assert_eq!(want.overlap_ratio(&partial), 0.5);
    }

    #[test]
    fn zero_weights_do_not_panic() {
        let w = Weights {
            skills: 0.0,
            keywords: 0.0,
            city: 0.0,
            salary: 0.0,
            experience: 0.0,
            education: 0.0,
        };
        assert_eq!(score(&job(), &resume(), &prefs(), &w).total, 0);
    }
}
