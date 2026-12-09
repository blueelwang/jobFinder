CREATE TABLE IF NOT EXISTS profiles (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    current_resume_id TEXT,
    preferences_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS resume_versions (
    id TEXT PRIMARY KEY NOT NULL,
    profile_id TEXT NOT NULL,
    file_name TEXT,
    format TEXT NOT NULL,
    raw_text TEXT NOT NULL,
    structured_json TEXT NOT NULL,
    redact_pii INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_resume_versions_profile
    ON resume_versions(profile_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY NOT NULL,
    source TEXT NOT NULL,
    source_job_id TEXT NOT NULL,
    dedup_key TEXT NOT NULL,
    job_json TEXT NOT NULL,
    company_size TEXT,
    financing_stage TEXT,
    industry TEXT,
    hr_name TEXT,
    hr_active TEXT,
    benefits_json TEXT NOT NULL DEFAULT '[]',
    fetched_at INTEGER NOT NULL,
    UNIQUE(source, source_job_id)
);

CREATE INDEX IF NOT EXISTS idx_jobs_source_fetched
    ON jobs(source, fetched_at DESC);

CREATE INDEX IF NOT EXISTS idx_jobs_dedup_key
    ON jobs(dedup_key);

CREATE TABLE IF NOT EXISTS job_marks (
    job_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    reason TEXT,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS analyses (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    target_id TEXT,
    resume_id TEXT,
    input_hash TEXT NOT NULL,
    model_id TEXT NOT NULL,
    prompt_version TEXT NOT NULL,
    result_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_analyses_kind_hash
    ON analyses(kind, input_hash);

CREATE INDEX IF NOT EXISTS idx_analyses_kind_target
    ON analyses(kind, target_id, created_at DESC);

CREATE TABLE IF NOT EXISTS skill_maps (
    id TEXT PRIMARY KEY NOT NULL,
    keyword TEXT NOT NULL,
    city TEXT,
    report_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_skill_maps_created
    ON skill_maps(created_at DESC);

CREATE TABLE IF NOT EXISTS quizzes (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    quiz_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_quizzes_created
    ON quizzes(created_at DESC);

CREATE TABLE IF NOT EXISTS quiz_attempts (
    id TEXT PRIMARY KEY NOT NULL,
    quiz_id TEXT NOT NULL,
    attempt_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_quiz_attempts_quiz
    ON quiz_attempts(quiz_id, created_at DESC);
