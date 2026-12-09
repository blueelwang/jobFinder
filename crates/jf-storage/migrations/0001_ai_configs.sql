CREATE TABLE IF NOT EXISTS ai_configs (
    id TEXT PRIMARY KEY NOT NULL,
    provider_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    model_id TEXT NOT NULL,
    key_masked TEXT NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    status TEXT NOT NULL DEFAULT 'untested',
    last_tested_at INTEGER,
    custom_base_url TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_ai_configs_single_default
    ON ai_configs(is_default)
    WHERE is_default = 1;
