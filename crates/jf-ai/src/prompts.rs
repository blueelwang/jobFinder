//! 版本化提示词模板（PRD NF-15，ARCHITECTURE 第 6.4 节）。

pub const RESUME_PARSE_VERSION: &str = "resume_parse/v1";
pub const RESUME_PARSE_SYSTEM: &str = include_str!("../prompts/resume_parse_v1.md");

pub const RESUME_REVIEW_VERSION: &str = "resume_review/v1";
pub const RESUME_REVIEW_SYSTEM: &str = include_str!("../prompts/resume_review_v1.md");

pub const JOB_INSIGHT_VERSION: &str = "job_insight/v1";
pub const JOB_INSIGHT_SYSTEM: &str = include_str!("../prompts/job_insight_v1.md");

pub const SKILL_MAP_VERSION: &str = "skill_map/v1";
pub const SKILL_MAP_SYSTEM: &str = include_str!("../prompts/skill_map_v1.md");

pub const SKILL_QUIZ_GENERATE_VERSION: &str = "skill_quiz_generate/v1";
pub const SKILL_QUIZ_GENERATE_SYSTEM: &str = include_str!("../prompts/skill_quiz_generate_v1.md");

pub const SKILL_QUIZ_GRADE_VERSION: &str = "skill_quiz_grade/v1";
pub const SKILL_QUIZ_GRADE_SYSTEM: &str = include_str!("../prompts/skill_quiz_grade_v1.md");
