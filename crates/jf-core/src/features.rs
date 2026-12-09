//! 职位仓储、标记、AI 分析结果、能力标签与能力测验领域模型（PRD 4.2 ~ 4.6）。

use serde::{Deserialize, Serialize};

use crate::CoreResult;
use crate::domain::Job;
use crate::matching::MatchScore;

// ---------- 职位列表与用户标记 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobMarkKind {
    Favorite,
    NotInterested,
    Applied,
}

impl JobMarkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Favorite => "favorite",
            Self::NotInterested => "not_interested",
            Self::Applied => "applied",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "favorite" => Some(Self::Favorite),
            "not_interested" => Some(Self::NotInterested),
            "applied" => Some(Self::Applied),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobMark {
    pub job_id: String,
    pub kind: JobMarkKind,
    pub reason: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredJob {
    pub id: String,
    pub job: Job,
    pub company_size: Option<String>,
    pub financing_stage: Option<String>,
    pub industry: Option<String>,
    pub hr_name: Option<String>,
    pub hr_active: Option<String>,
    #[serde(default)]
    pub benefits: Vec<String>,
    pub dedup_key: String,
    pub fetched_at: i64,
}

/// 匹配分的计算依据，避免未上传简历时展示误导性的默认分。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreBasis {
    /// 既未上传简历也未设置求职偏好，不展示匹配分
    None,
    /// 仅根据求职偏好（关键词 / 城市 / 薪资）计算
    PrefsOnly,
    /// 基于已上传简历与求职偏好综合计算
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoredJob {
    pub stored: StoredJob,
    pub score: Option<MatchScore>,
    pub score_basis: ScoreBasis,
    pub matched_skills: Vec<String>,
    pub mark: Option<JobMark>,
}

pub trait JobRepository: Send + Sync {
    fn upsert_batch(&self, jobs: &[StoredJob]) -> CoreResult<usize>;
    fn list(&self, source_filter: Option<&str>, limit: usize) -> CoreResult<Vec<StoredJob>>;
    fn get(&self, id: &str) -> CoreResult<Option<StoredJob>>;
    fn set_mark(&self, mark: &JobMark) -> CoreResult<()>;
    fn clear_mark(&self, job_id: &str) -> CoreResult<()>;
    fn list_marks(&self) -> CoreResult<Vec<JobMark>>;
}

// ---------- 职位详情 AI 匹配分析（PRD 4.3） ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillGapItem {
    pub skill: String,
    /// `"hard"`（硬性要求）或 `"bonus"`（加分项）
    pub importance: String,
    pub jd_evidence: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedRequirement {
    pub requirement: String,
    pub resume_evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanyAttractiveness {
    pub summary: String,
    #[serde(default)]
    pub highlights: Vec<String>,
    #[serde(default)]
    pub risks: Vec<String>,
    pub salary_competitiveness: String,
    /// 明确声明模型推断部分仅供参考（PRD 4.3）
    pub disclaimer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobInsightResult {
    pub overall_score: u8,
    /// `"strongly_recommend"` | `"worth_trying"` | `"not_recommended"`
    pub verdict: String,
    pub verdict_summary: String,
    #[serde(default)]
    pub matched_requirements: Vec<MatchedRequirement>,
    #[serde(default)]
    pub missing_skills: Vec<SkillGapItem>,
    pub company_attractiveness: CompanyAttractiveness,
    pub career_outlook: String,
    #[serde(default)]
    pub action_suggestions: Vec<String>,
    /// 供用户一键复制到原平台手动发送（PRD JI-5）
    pub greeting_draft: Option<String>,
}

// ---------- 简历分析（PRD 4.4） ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeDimensionScore {
    pub dimension: String,
    pub score: u8,
    pub comment: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeSuggestion {
    pub section: String,
    pub issue: String,
    pub original: String,
    pub suggested: String,
    pub priority: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeReviewResult {
    pub overall_score: u8,
    pub target_role: String,
    pub role_match_score: u8,
    pub summary: String,
    #[serde(default)]
    pub dimensions: Vec<ResumeDimensionScore>,
    #[serde(default)]
    pub strengths: Vec<String>,
    #[serde(default)]
    pub suggestions: Vec<ResumeSuggestion>,
}

// ---------- 通用 AI 分析缓存记录 ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisRecord {
    pub id: String,
    /// `"job_insight"` | `"resume_review"`
    pub kind: String,
    pub target_id: Option<String>,
    pub resume_id: Option<String>,
    pub input_hash: String,
    pub model_id: String,
    pub prompt_version: String,
    pub result_json: String,
    pub created_at: i64,
}

pub trait AnalysisRepository: Send + Sync {
    fn find_by_hash(&self, kind: &str, input_hash: &str) -> CoreResult<Option<AnalysisRecord>>;
    fn save(&self, record: &AnalysisRecord) -> CoreResult<()>;
    fn list_by_kind(
        &self,
        kind: &str,
        target_id: Option<&str>,
        limit: usize,
    ) -> CoreResult<Vec<AnalysisRecord>>;
}

// ---------- 能力标签（PRD 4.5） ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillTagItem {
    pub name: String,
    /// `"language"` | `"framework"` | `"tool"` | `"domain"` | `"soft_skill"`
    pub category: String,
    /// 在样本 JD 中的出现占比（0–100）
    pub frequency_percent: u8,
    /// 硬性要求占比（0–100）
    pub required_percent: u8,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub source_job_titles: Vec<String>,
    /// 与用户简历对照结果
    pub user_has: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilteredRequirement {
    pub requirement: String,
    /// `"low_frequency"` | `"level_mismatch"` | `"stack_stuffing"` | `"timeline_conflict"` | `"discriminatory"` | `"vague"`
    pub reason_type: String,
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillMapReport {
    pub id: String,
    pub keyword: String,
    pub city: Option<String>,
    pub sample_count: usize,
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<SkillTagItem>,
    #[serde(default)]
    pub filtered_out: Vec<FilteredRequirement>,
    pub model_id: String,
    pub created_at: i64,
}

pub trait SkillMapRepository: Send + Sync {
    fn save(&self, report: &SkillMapReport) -> CoreResult<()>;
    fn list(&self, limit: usize) -> CoreResult<Vec<SkillMapReport>>;
    fn get(&self, id: &str) -> CoreResult<Option<SkillMapReport>>;
}

// ---------- 能力测验（PRD 4.6） ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionType {
    SingleChoice,
    MultiChoice,
    TrueFalse,
    ShortAnswer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizQuestion {
    pub id: String,
    pub skill: String,
    pub difficulty: String,
    pub kind: QuestionType,
    pub prompt: String,
    #[serde(default)]
    pub options: Vec<String>,
    /// 客观题标准答案（如 ["A"] / ["A","C"] / ["true"]）；简答题为参考要点
    #[serde(default)]
    pub correct_answers: Vec<String>,
    pub reference_explanation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizRecord {
    pub id: String,
    pub title: String,
    pub difficulty: String,
    #[serde(default)]
    pub skills: Vec<String>,
    pub questions: Vec<QuizQuestion>,
    pub model_id: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserAnswer {
    pub question_id: String,
    #[serde(default)]
    pub selected: Vec<String>,
    pub text_answer: Option<String>,
    /// 用户反馈题目有误，不计入得分（PRD 4.6）
    #[serde(default)]
    pub reported_invalid: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradedQuestion {
    pub question_id: String,
    pub skill: String,
    pub score: u8,
    pub max_score: u8,
    pub is_correct: bool,
    pub excluded_as_invalid: bool,
    pub feedback: String,
    pub reference_answer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillMastery {
    pub skill: String,
    /// 0–100
    pub mastery_percent: u8,
    pub gap_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImprovementStep {
    pub priority: String,
    pub topic: String,
    pub learning_path: String,
    pub resource_types: Vec<String>,
    pub estimated_hours: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizAttemptReport {
    pub id: String,
    pub quiz_id: String,
    pub total_score: u8,
    pub graded_questions: Vec<GradedQuestion>,
    pub skill_mastery: Vec<SkillMastery>,
    pub summary: String,
    pub improvement_plan: Vec<ImprovementStep>,
    pub created_at: i64,
}

pub trait QuizRepository: Send + Sync {
    fn save_quiz(&self, quiz: &QuizRecord) -> CoreResult<()>;
    fn get_quiz(&self, id: &str) -> CoreResult<Option<QuizRecord>>;
    fn list_quizzes(&self, limit: usize) -> CoreResult<Vec<QuizRecord>>;
    fn save_attempt(&self, attempt: &QuizAttemptReport) -> CoreResult<()>;
    fn list_attempts(
        &self,
        quiz_id: Option<&str>,
        limit: usize,
    ) -> CoreResult<Vec<QuizAttemptReport>>;
}

/// 客观题本地判分纯函数（PRD SQ-5）：反馈有误的题目不计入得分。
pub fn grade_objective_question(q: &QuizQuestion, ans: &UserAnswer) -> GradedQuestion {
    if ans.reported_invalid {
        return GradedQuestion {
            question_id: q.id.clone(),
            skill: q.skill.clone(),
            score: 0,
            max_score: 0,
            is_correct: false,
            excluded_as_invalid: true,
            feedback: "已标记为题目有误，本题不计入总分。".into(),
            reference_answer: q.reference_explanation.clone(),
        };
    }

    let mut expected: Vec<String> = q
        .correct_answers
        .iter()
        .map(|s| s.trim().to_lowercase())
        .collect();
    expected.sort();
    expected.dedup();

    let mut actual: Vec<String> = ans
        .selected
        .iter()
        .map(|s| s.trim().to_lowercase())
        .collect();
    actual.sort();
    actual.dedup();

    let is_correct = !expected.is_empty() && expected == actual;
    GradedQuestion {
        question_id: q.id.clone(),
        skill: q.skill.clone(),
        score: if is_correct { 100 } else { 0 },
        max_score: 100,
        is_correct,
        excluded_as_invalid: false,
        feedback: if is_correct {
            "回答正确。".into()
        } else {
            format!(
                "参考答案：{}。{}",
                q.correct_answers.join(", "),
                q.reference_explanation
            )
        },
        reference_answer: q.reference_explanation.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grades_objective_questions_and_excludes_invalid() {
        let q = QuizQuestion {
            id: "q1".into(),
            skill: "Rust".into(),
            difficulty: "mid".into(),
            kind: QuestionType::MultiChoice,
            prompt: "Select ownership rules".into(),
            options: vec![
                "A. one owner".into(),
                "B. GC".into(),
                "C. drop on scope exit".into(),
            ],
            correct_answers: vec!["A".into(), "C".into()],
            reference_explanation: "Rust uses RAII ownership without GC.".into(),
        };

        let ok = grade_objective_question(
            &q,
            &UserAnswer {
                question_id: "q1".into(),
                selected: vec!["c".into(), "a".into()],
                text_answer: None,
                reported_invalid: false,
            },
        );
        assert!(ok.is_correct);
        assert_eq!(ok.score, 100);

        let excluded = grade_objective_question(
            &q,
            &UserAnswer {
                question_id: "q1".into(),
                selected: vec!["B".into()],
                text_answer: None,
                reported_invalid: true,
            },
        );
        assert!(excluded.excluded_as_invalid);
        assert_eq!(excluded.max_score, 0);
    }
}
