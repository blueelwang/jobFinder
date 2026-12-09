//! 简历档案、求职偏好、职位、分析缓存、能力标签与测验的 SQLite 仓储实现。

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use jf_core::features::{
    AnalysisRecord, AnalysisRepository, JobMark, JobMarkKind, JobRepository, QuizAttemptReport,
    QuizRecord, QuizRepository, SkillMapReport, SkillMapRepository, StoredJob,
};
use jf_core::profile::{
    ProfileRepository, ResumeFormat, ResumeVersion, StructuredResume, UserPreferences, UserProfile,
};
use jf_core::{CoreError, CoreResult};
use rusqlite::{OptionalExtension, Row, params};

use crate::db::Database;

const DEFAULT_PROFILE_ID: &str = "default";

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

// ---------- ProfileRepository ----------

pub struct SqliteProfileRepository {
    db: Arc<Database>,
}

impl SqliteProfileRepository {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

fn map_resume_row(row: &Row<'_>) -> rusqlite::Result<ResumeVersion> {
    let format_raw: String = row.get("format")?;
    let structured_raw: String = row.get("structured_json")?;
    let redact_int: i64 = row.get("redact_pii")?;
    let structured: StructuredResume = serde_json::from_str(&structured_raw).unwrap_or_default();
    Ok(ResumeVersion {
        id: row.get("id")?,
        profile_id: row.get("profile_id")?,
        file_name: row.get("file_name")?,
        format: ResumeFormat::parse(&format_raw),
        raw_text: row.get("raw_text")?,
        structured,
        redact_pii: redact_int != 0,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

impl ProfileRepository for SqliteProfileRepository {
    fn get_default(&self) -> CoreResult<UserProfile> {
        self.db.with_conn(|conn| {
            let row: Option<(String, String, Option<String>, String, i64)> = conn
                .query_row(
                    "SELECT id, name, current_resume_id, preferences_json, updated_at
                     FROM profiles WHERE id = ?1",
                    params![DEFAULT_PROFILE_ID],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            let (id, name, current_resume_id, prefs_json, updated_at) = match row {
                Some(v) => v,
                None => {
                    let now = now_unix();
                    let default_prefs = UserPreferences::default();
                    let json = serde_json::to_string(&default_prefs)
                        .map_err(|e| CoreError::Storage(e.to_string()))?;
                    conn.execute(
                        "INSERT INTO profiles (id, name, current_resume_id, preferences_json, updated_at)
                         VALUES (?1, ?2, NULL, ?3, ?4)",
                        params![DEFAULT_PROFILE_ID, "默认求职方向", json, now],
                    )
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                    (
                        DEFAULT_PROFILE_ID.to_string(),
                        "默认求职方向".to_string(),
                        None,
                        json,
                        now,
                    )
                }
            };

            let preferences: UserPreferences =
                serde_json::from_str(&prefs_json).unwrap_or_default();

            let current_resume = match current_resume_id {
                Some(rid) => conn
                    .query_row(
                        "SELECT id, profile_id, file_name, format, raw_text, structured_json,
                                redact_pii, created_at, updated_at
                         FROM resume_versions WHERE id = ?1",
                        params![rid],
                        map_resume_row,
                    )
                    .optional()
                    .map_err(|e| CoreError::Storage(e.to_string()))?,
                None => None,
            };

            Ok(UserProfile {
                id,
                name,
                current_resume,
                preferences,
                updated_at,
            })
        })
    }

    fn save_resume(&self, resume: &ResumeVersion) -> CoreResult<()> {
        let structured_json = serde_json::to_string(&resume.structured)
            .map_err(|e| CoreError::Storage(e.to_string()))?;

        self.db.with_conn(|conn| {
            let tx = conn
                .transaction()
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            tx.execute(
                "INSERT INTO resume_versions (
                    id, profile_id, file_name, format, raw_text, structured_json,
                    redact_pii, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                    file_name = excluded.file_name,
                    format = excluded.format,
                    raw_text = excluded.raw_text,
                    structured_json = excluded.structured_json,
                    redact_pii = excluded.redact_pii,
                    updated_at = excluded.updated_at",
                params![
                    resume.id,
                    resume.profile_id,
                    resume.file_name,
                    resume.format.as_str(),
                    resume.raw_text,
                    structured_json,
                    if resume.redact_pii { 1i64 } else { 0i64 },
                    resume.created_at,
                    resume.updated_at,
                ],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;

            tx.execute(
                "UPDATE profiles SET current_resume_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![resume.id, resume.updated_at, resume.profile_id],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;

            tx.commit().map_err(|e| CoreError::Storage(e.to_string()))
        })
    }

    fn list_resumes(&self, profile_id: &str) -> CoreResult<Vec<ResumeVersion>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, profile_id, file_name, format, raw_text, structured_json,
                            redact_pii, created_at, updated_at
                     FROM resume_versions WHERE profile_id = ?1
                     ORDER BY updated_at DESC",
                )
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![profile_id], map_resume_row)
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(|e| CoreError::Storage(e.to_string()))?);
            }
            Ok(out)
        })
    }

    fn save_preferences(&self, profile_id: &str, prefs: &UserPreferences) -> CoreResult<()> {
        let json = serde_json::to_string(prefs).map_err(|e| CoreError::Storage(e.to_string()))?;
        let now = now_unix();
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE profiles SET preferences_json = ?1, updated_at = ?2 WHERE id = ?3",
                    params![json, now, profile_id],
                )
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            if changed == 0 {
                return Err(CoreError::NotFound(format!("profile {profile_id}")));
            }
            Ok(())
        })
    }
}

// ---------- JobRepository ----------

pub struct SqliteJobRepository {
    db: Arc<Database>,
}

impl SqliteJobRepository {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

fn map_job_row(row: &Row<'_>) -> rusqlite::Result<StoredJob> {
    let job_raw: String = row.get("job_json")?;
    let benefits_raw: String = row.get("benefits_json")?;
    let job = serde_json::from_str(&job_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let benefits: Vec<String> = serde_json::from_str(&benefits_raw).unwrap_or_default();
    Ok(StoredJob {
        id: row.get("id")?,
        job,
        company_size: row.get("company_size")?,
        financing_stage: row.get("financing_stage")?,
        industry: row.get("industry")?,
        hr_name: row.get("hr_name")?,
        hr_active: row.get("hr_active")?,
        benefits,
        dedup_key: row.get("dedup_key")?,
        fetched_at: row.get("fetched_at")?,
    })
}

impl JobRepository for SqliteJobRepository {
    fn upsert_batch(&self, jobs: &[StoredJob]) -> CoreResult<usize> {
        self.db.with_conn(|conn| {
            let tx = conn
                .transaction()
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let mut count = 0usize;
            for item in jobs {
                let job_json = serde_json::to_string(&item.job)
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                let benefits_json = serde_json::to_string(&item.benefits)
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                tx.execute(
                    "INSERT INTO jobs (
                        id, source, source_job_id, dedup_key, job_json,
                        company_size, financing_stage, industry, hr_name, hr_active,
                        benefits_json, fetched_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                     ON CONFLICT(source, source_job_id) DO UPDATE SET
                        dedup_key = excluded.dedup_key,
                        job_json = excluded.job_json,
                        company_size = COALESCE(excluded.company_size, jobs.company_size),
                        financing_stage = COALESCE(excluded.financing_stage, jobs.financing_stage),
                        industry = COALESCE(excluded.industry, jobs.industry),
                        hr_name = COALESCE(excluded.hr_name, jobs.hr_name),
                        hr_active = COALESCE(excluded.hr_active, jobs.hr_active),
                        benefits_json = excluded.benefits_json,
                        fetched_at = excluded.fetched_at",
                    params![
                        item.id,
                        item.job.source.0,
                        item.job.source_job_id.0,
                        item.dedup_key,
                        job_json,
                        item.company_size,
                        item.financing_stage,
                        item.industry,
                        item.hr_name,
                        item.hr_active,
                        benefits_json,
                        item.fetched_at,
                    ],
                )
                .map_err(|e| CoreError::Storage(e.to_string()))?;
                count += 1;
            }
            tx.commit().map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(count)
        })
    }

    fn list(&self, source_filter: Option<&str>, limit: usize) -> CoreResult<Vec<StoredJob>> {
        let lim = i64::try_from(limit).unwrap_or(500);
        self.db.with_conn(|conn| {
            let mut out = Vec::new();
            if let Some(src) = source_filter {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, dedup_key, job_json, company_size, financing_stage,
                                industry, hr_name, hr_active, benefits_json, fetched_at
                         FROM jobs WHERE source = ?1
                         ORDER BY fetched_at DESC LIMIT ?2",
                    )
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map(params![src, lim], map_job_row)
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                for r in rows {
                    out.push(r.map_err(|e| CoreError::Storage(e.to_string()))?);
                }
            } else {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, dedup_key, job_json, company_size, financing_stage,
                                industry, hr_name, hr_active, benefits_json, fetched_at
                         FROM jobs ORDER BY fetched_at DESC LIMIT ?1",
                    )
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map(params![lim], map_job_row)
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                for r in rows {
                    out.push(r.map_err(|e| CoreError::Storage(e.to_string()))?);
                }
            }
            Ok(out)
        })
    }

    fn get(&self, id: &str) -> CoreResult<Option<StoredJob>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, dedup_key, job_json, company_size, financing_stage,
                        industry, hr_name, hr_active, benefits_json, fetched_at
                 FROM jobs WHERE id = ?1",
                params![id],
                map_job_row,
            )
            .optional()
            .map_err(|e| CoreError::Storage(e.to_string()))
        })
    }

    fn set_mark(&self, mark: &JobMark) -> CoreResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO job_marks (job_id, kind, reason, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(job_id) DO UPDATE SET
                    kind = excluded.kind,
                    reason = excluded.reason,
                    updated_at = excluded.updated_at",
                params![
                    mark.job_id,
                    mark.kind.as_str(),
                    mark.reason,
                    mark.updated_at
                ],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    fn clear_mark(&self, job_id: &str) -> CoreResult<()> {
        self.db.with_conn(|conn| {
            conn.execute("DELETE FROM job_marks WHERE job_id = ?1", params![job_id])
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    fn list_marks(&self) -> CoreResult<Vec<JobMark>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT job_id, kind, reason, updated_at FROM job_marks")
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| {
                    let kind_raw: String = r.get(1)?;
                    Ok(JobMark {
                        job_id: r.get(0)?,
                        kind: JobMarkKind::parse(&kind_raw).unwrap_or(JobMarkKind::Favorite),
                        reason: r.get(2)?,
                        updated_at: r.get(3)?,
                    })
                })
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(|e| CoreError::Storage(e.to_string()))?);
            }
            Ok(out)
        })
    }
}

// ---------- AnalysisRepository ----------

pub struct SqliteAnalysisRepository {
    db: Arc<Database>,
}

impl SqliteAnalysisRepository {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

fn map_analysis_row(row: &Row<'_>) -> rusqlite::Result<AnalysisRecord> {
    Ok(AnalysisRecord {
        id: row.get("id")?,
        kind: row.get("kind")?,
        target_id: row.get("target_id")?,
        resume_id: row.get("resume_id")?,
        input_hash: row.get("input_hash")?,
        model_id: row.get("model_id")?,
        prompt_version: row.get("prompt_version")?,
        result_json: row.get("result_json")?,
        created_at: row.get("created_at")?,
    })
}

impl AnalysisRepository for SqliteAnalysisRepository {
    fn find_by_hash(&self, kind: &str, input_hash: &str) -> CoreResult<Option<AnalysisRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, kind, target_id, resume_id, input_hash, model_id,
                        prompt_version, result_json, created_at
                 FROM analyses WHERE kind = ?1 AND input_hash = ?2",
                params![kind, input_hash],
                map_analysis_row,
            )
            .optional()
            .map_err(|e| CoreError::Storage(e.to_string()))
        })
    }

    fn save(&self, record: &AnalysisRecord) -> CoreResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO analyses (
                    id, kind, target_id, resume_id, input_hash, model_id,
                    prompt_version, result_json, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(kind, input_hash) DO UPDATE SET
                    model_id = excluded.model_id,
                    prompt_version = excluded.prompt_version,
                    result_json = excluded.result_json,
                    created_at = excluded.created_at",
                params![
                    record.id,
                    record.kind,
                    record.target_id,
                    record.resume_id,
                    record.input_hash,
                    record.model_id,
                    record.prompt_version,
                    record.result_json,
                    record.created_at,
                ],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    fn list_by_kind(
        &self,
        kind: &str,
        target_id: Option<&str>,
        limit: usize,
    ) -> CoreResult<Vec<AnalysisRecord>> {
        let lim = i64::try_from(limit).unwrap_or(20);
        self.db.with_conn(|conn| {
            let mut out = Vec::new();
            if let Some(tid) = target_id {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, kind, target_id, resume_id, input_hash, model_id,
                                prompt_version, result_json, created_at
                         FROM analyses WHERE kind = ?1 AND target_id = ?2
                         ORDER BY created_at DESC LIMIT ?3",
                    )
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map(params![kind, tid, lim], map_analysis_row)
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                for r in rows {
                    out.push(r.map_err(|e| CoreError::Storage(e.to_string()))?);
                }
            } else {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, kind, target_id, resume_id, input_hash, model_id,
                                prompt_version, result_json, created_at
                         FROM analyses WHERE kind = ?1
                         ORDER BY created_at DESC LIMIT ?2",
                    )
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map(params![kind, lim], map_analysis_row)
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                for r in rows {
                    out.push(r.map_err(|e| CoreError::Storage(e.to_string()))?);
                }
            }
            Ok(out)
        })
    }
}

// ---------- SkillMapRepository ----------

pub struct SqliteSkillMapRepository {
    db: Arc<Database>,
}

impl SqliteSkillMapRepository {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

impl SkillMapRepository for SqliteSkillMapRepository {
    fn save(&self, report: &SkillMapReport) -> CoreResult<()> {
        let json = serde_json::to_string(report).map_err(|e| CoreError::Storage(e.to_string()))?;
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO skill_maps (id, keyword, city, report_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET report_json = excluded.report_json",
                params![
                    report.id,
                    report.keyword,
                    report.city,
                    json,
                    report.created_at
                ],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    fn list(&self, limit: usize) -> CoreResult<Vec<SkillMapReport>> {
        let lim = i64::try_from(limit).unwrap_or(20);
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT report_json FROM skill_maps ORDER BY created_at DESC LIMIT ?1")
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![lim], |r| r.get::<_, String>(0))
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let mut out = Vec::new();
            for raw in rows {
                let s = raw.map_err(|e| CoreError::Storage(e.to_string()))?;
                if let Ok(item) = serde_json::from_str(&s) {
                    out.push(item);
                }
            }
            Ok(out)
        })
    }

    fn get(&self, id: &str) -> CoreResult<Option<SkillMapReport>> {
        self.db.with_conn(|conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT report_json FROM skill_maps WHERE id = ?1",
                    params![id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            match raw {
                Some(s) => serde_json::from_str(&s)
                    .map(Some)
                    .map_err(|e| CoreError::Storage(e.to_string())),
                None => Ok(None),
            }
        })
    }
}

// ---------- QuizRepository ----------

pub struct SqliteQuizRepository {
    db: Arc<Database>,
}

impl SqliteQuizRepository {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

impl QuizRepository for SqliteQuizRepository {
    fn save_quiz(&self, quiz: &QuizRecord) -> CoreResult<()> {
        let json = serde_json::to_string(quiz).map_err(|e| CoreError::Storage(e.to_string()))?;
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO quizzes (id, title, quiz_json, created_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET quiz_json = excluded.quiz_json",
                params![quiz.id, quiz.title, json, quiz.created_at],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    fn get_quiz(&self, id: &str) -> CoreResult<Option<QuizRecord>> {
        self.db.with_conn(|conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT quiz_json FROM quizzes WHERE id = ?1",
                    params![id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            match raw {
                Some(s) => serde_json::from_str(&s)
                    .map(Some)
                    .map_err(|e| CoreError::Storage(e.to_string())),
                None => Ok(None),
            }
        })
    }

    fn list_quizzes(&self, limit: usize) -> CoreResult<Vec<QuizRecord>> {
        let lim = i64::try_from(limit).unwrap_or(20);
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT quiz_json FROM quizzes ORDER BY created_at DESC LIMIT ?1")
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![lim], |r| r.get::<_, String>(0))
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            let mut out = Vec::new();
            for raw in rows {
                let s = raw.map_err(|e| CoreError::Storage(e.to_string()))?;
                if let Ok(item) = serde_json::from_str(&s) {
                    out.push(item);
                }
            }
            Ok(out)
        })
    }

    fn save_attempt(&self, attempt: &QuizAttemptReport) -> CoreResult<()> {
        let json = serde_json::to_string(attempt).map_err(|e| CoreError::Storage(e.to_string()))?;
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO quiz_attempts (id, quiz_id, attempt_json, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![attempt.id, attempt.quiz_id, json, attempt.created_at],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(())
        })
    }

    fn list_attempts(
        &self,
        quiz_id: Option<&str>,
        limit: usize,
    ) -> CoreResult<Vec<QuizAttemptReport>> {
        let lim = i64::try_from(limit).unwrap_or(20);
        self.db.with_conn(|conn| {
            let mut out = Vec::new();
            let raws: Vec<String> = if let Some(qid) = quiz_id {
                let mut stmt = conn
                    .prepare(
                        "SELECT attempt_json FROM quiz_attempts WHERE quiz_id = ?1
                         ORDER BY created_at DESC LIMIT ?2",
                    )
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map(params![qid, lim], |r| r.get::<_, String>(0))
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(|e| CoreError::Storage(e.to_string()))?
            } else {
                let mut stmt = conn
                    .prepare(
                        "SELECT attempt_json FROM quiz_attempts ORDER BY created_at DESC LIMIT ?1",
                    )
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map(params![lim], |r| r.get::<_, String>(0))
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(|e| CoreError::Storage(e.to_string()))?
            };

            for s in raws {
                if let Ok(item) = serde_json::from_str(&s) {
                    out.push(item);
                }
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jf_core::domain::{Education, Job, SalaryRange, SourceId, SourceJobId};

    #[test]
    fn profile_and_resume_roundtrip() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let repo = SqliteProfileRepository::new(db);

        let profile = repo.get_default().unwrap();
        assert_eq!(profile.id, "default");
        assert!(profile.current_resume.is_none());

        let resume = ResumeVersion {
            id: "res-1".into(),
            profile_id: profile.id.clone(),
            file_name: Some("cv.pdf".into()),
            format: ResumeFormat::Pdf,
            raw_text: "Rust 工程师".into(),
            structured: StructuredResume {
                years_of_experience: 4,
                education: Some(Education::Bachelor),
                skills: vec!["Rust".into(), "SQLite".into()],
                ..Default::default()
            },
            redact_pii: true,
            created_at: 100,
            updated_at: 100,
        };
        repo.save_resume(&resume).unwrap();

        let prefs = UserPreferences {
            keywords: vec!["Rust".into()],
            cities: vec!["杭州".into()],
            salary_min: Some(25_000),
            salary_max: Some(40_000),
            ..Default::default()
        };
        repo.save_preferences(&profile.id, &prefs).unwrap();

        let loaded = repo.get_default().unwrap();
        assert_eq!(loaded.current_resume.unwrap().id, "res-1");
        assert_eq!(loaded.preferences.cities, vec!["杭州"]);
    }

    #[test]
    fn jobs_marks_and_analysis_cache_roundtrip() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let job_repo = SqliteJobRepository::new(db.clone());
        let analysis_repo = SqliteAnalysisRepository::new(db);

        let stored = StoredJob {
            id: "boss:101".into(),
            job: Job {
                source: SourceId("boss".into()),
                source_job_id: SourceJobId("101".into()),
                title: "Rust 后端工程师".into(),
                company: "测试科技".into(),
                city: "杭州".into(),
                district: Some("西湖区".into()),
                salary: Some(SalaryRange {
                    min: 25_000,
                    max: 40_000,
                    months: 14,
                }),
                salary_note: None,
                min_years: Some(3),
                education: Education::Bachelor,
                skills: vec!["Rust".into()],
                description: "高并发服务".into(),
                url: "https://www.zhipin.com/job_detail/101.html".into(),
            },
            company_size: Some("100-499人".into()),
            financing_stage: Some("B轮".into()),
            industry: Some("互联网".into()),
            hr_name: Some("李女士".into()),
            hr_active: Some("刚刚活跃".into()),
            benefits: vec!["双休".into()],
            dedup_key: "测试科技|rust后端工程师|杭州".into(),
            fetched_at: 100,
        };

        job_repo.upsert_batch(&[stored]).unwrap();
        assert_eq!(job_repo.list(Some("boss"), 10).unwrap().len(), 1);
        assert_eq!(job_repo.list(Some("chinahr"), 10).unwrap().len(), 0);

        job_repo
            .set_mark(&JobMark {
                job_id: "boss:101".into(),
                kind: JobMarkKind::Favorite,
                reason: None,
                updated_at: 200,
            })
            .unwrap();
        assert_eq!(job_repo.list_marks().unwrap().len(), 1);

        let rec = AnalysisRecord {
            id: "a1".into(),
            kind: "job_insight".into(),
            target_id: Some("boss:101".into()),
            resume_id: Some("res-1".into()),
            input_hash: "hash-abc".into(),
            model_id: "deepseek-chat".into(),
            prompt_version: "v1".into(),
            result_json: r#"{"overall_score":88}"#.into(),
            created_at: 300,
        };
        analysis_repo.save(&rec).unwrap();
        assert!(
            analysis_repo
                .find_by_hash("job_insight", "hash-abc")
                .unwrap()
                .is_some()
        );
    }
}
