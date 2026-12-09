//! `AiConfigRepository` 的 SQLite 实现（SPEC-ai-gateway 第 3.3 节）。

use std::sync::Arc;

use jf_core::ai::{AiConfigRecord, AiConfigRepository, ConfigStatus};
use jf_core::{CoreError, CoreResult};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::Database;

pub struct SqliteAiConfigRepository {
    db: Arc<Database>,
}

impl SqliteAiConfigRepository {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

fn map_row(row: &Row<'_>) -> rusqlite::Result<AiConfigRecord> {
    let status_raw: String = row.get("status")?;
    let is_default_int: i64 = row.get("is_default")?;
    Ok(AiConfigRecord {
        id: row.get("id")?,
        provider_id: row.get("provider_id")?,
        display_name: row.get("display_name")?,
        model_id: row.get("model_id")?,
        key_masked: row.get("key_masked")?,
        is_default: is_default_int != 0,
        status: ConfigStatus::parse(&status_raw),
        last_tested_at: row.get("last_tested_at")?,
        custom_base_url: row.get("custom_base_url")?,
        custom_protocol: row.get("custom_protocol")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn list_in_conn(conn: &Connection) -> CoreResult<Vec<AiConfigRecord>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, provider_id, display_name, model_id, key_masked, is_default,
                    status, last_tested_at, custom_base_url, custom_protocol, created_at, updated_at
             FROM ai_configs
             ORDER BY is_default DESC, updated_at DESC, created_at DESC",
        )
        .map_err(|e| CoreError::Storage(e.to_string()))?;

    let rows = stmt
        .query_map([], map_row)
        .map_err(|e| CoreError::Storage(e.to_string()))?;

    let mut result = Vec::new();
    for row in rows {
        result.push(row.map_err(|e| CoreError::Storage(e.to_string()))?);
    }
    Ok(result)
}

impl AiConfigRepository for SqliteAiConfigRepository {
    fn list(&self) -> CoreResult<Vec<AiConfigRecord>> {
        self.db.with_conn(|conn| list_in_conn(conn))
    }

    fn get(&self, id: &str) -> CoreResult<Option<AiConfigRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, provider_id, display_name, model_id, key_masked, is_default,
                        status, last_tested_at, custom_base_url, custom_protocol, created_at, updated_at
                 FROM ai_configs
                 WHERE id = ?1",
                params![id],
                map_row,
            )
            .optional()
            .map_err(|e| CoreError::Storage(e.to_string()))
        })
    }

    fn upsert(&self, record: &AiConfigRecord) -> CoreResult<()> {
        self.db.with_conn(|conn| {
            let tx = conn
                .transaction()
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            if record.is_default {
                tx.execute(
                    "UPDATE ai_configs SET is_default = 0 WHERE is_default = 1",
                    [],
                )
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            }

            tx.execute(
                "INSERT INTO ai_configs (
                    id, provider_id, display_name, model_id, key_masked, is_default,
                    status, last_tested_at, custom_base_url, custom_protocol, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(id) DO UPDATE SET
                    provider_id = excluded.provider_id,
                    display_name = excluded.display_name,
                    model_id = excluded.model_id,
                    key_masked = excluded.key_masked,
                    is_default = excluded.is_default,
                    status = excluded.status,
                    last_tested_at = excluded.last_tested_at,
                    custom_base_url = excluded.custom_base_url,
                    custom_protocol = excluded.custom_protocol,
                    updated_at = excluded.updated_at",
                params![
                    record.id,
                    record.provider_id,
                    record.display_name,
                    record.model_id,
                    record.key_masked,
                    if record.is_default { 1i64 } else { 0i64 },
                    record.status.as_str(),
                    record.last_tested_at,
                    record.custom_base_url,
                    record.custom_protocol,
                    record.created_at,
                    record.updated_at,
                ],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;

            tx.commit().map_err(|e| CoreError::Storage(e.to_string()))
        })
    }

    fn set_default(&self, id: &str) -> CoreResult<Vec<AiConfigRecord>> {
        self.db.with_conn(|conn| {
            let tx = conn
                .transaction()
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM ai_configs WHERE id = ?1)",
                    params![id],
                    |row| row.get(0),
                )
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            if !exists {
                return Err(CoreError::NotFound(format!("ai config {id}")));
            }

            tx.execute(
                "UPDATE ai_configs SET is_default = 0 WHERE is_default = 1",
                [],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;
            tx.execute(
                "UPDATE ai_configs SET is_default = 1 WHERE id = ?1",
                params![id],
            )
            .map_err(|e| CoreError::Storage(e.to_string()))?;

            let items = list_in_conn(&tx)?;
            tx.commit().map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(items)
        })
    }

    fn update_status(&self, id: &str, status: ConfigStatus, tested_at: i64) -> CoreResult<()> {
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE ai_configs
                     SET status = ?1, last_tested_at = ?2, updated_at = ?2
                     WHERE id = ?3",
                    params![status.as_str(), tested_at, id],
                )
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            if changed == 0 {
                return Err(CoreError::NotFound(format!("ai config {id}")));
            }
            Ok(())
        })
    }

    fn delete(&self, id: &str) -> CoreResult<Vec<AiConfigRecord>> {
        self.db.with_conn(|conn| {
            let tx = conn
                .transaction()
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            let was_default: Option<i64> = tx
                .query_row(
                    "SELECT is_default FROM ai_configs WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            if was_default.is_none() {
                return Err(CoreError::NotFound(format!("ai config {id}")));
            }

            tx.execute("DELETE FROM ai_configs WHERE id = ?1", params![id])
                .map_err(|e| CoreError::Storage(e.to_string()))?;

            // 若删掉的是默认配置且仍有其他配置，自动将最近更新的一条设为默认
            if was_default == Some(1) {
                let fallback_id: Option<String> = tx
                    .query_row(
                        "SELECT id FROM ai_configs ORDER BY updated_at DESC, created_at DESC LIMIT 1",
                        [],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|e| CoreError::Storage(e.to_string()))?;

                if let Some(next_id) = fallback_id {
                    tx.execute(
                        "UPDATE ai_configs SET is_default = 1 WHERE id = ?1",
                        params![next_id],
                    )
                    .map_err(|e| CoreError::Storage(e.to_string()))?;
                }
            }

            let items = list_in_conn(&tx)?;
            tx.commit().map_err(|e| CoreError::Storage(e.to_string()))?;
            Ok(items)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, is_default: bool, updated_at: i64) -> AiConfigRecord {
        AiConfigRecord {
            id: id.into(),
            provider_id: "deepseek".into(),
            display_name: format!("DeepSeek-{id}"),
            model_id: "deepseek-chat".into(),
            key_masked: "sk-****1234".into(),
            is_default,
            status: ConfigStatus::Untested,
            last_tested_at: None,
            custom_base_url: None,
            custom_protocol: None,
            created_at: 100,
            updated_at,
        }
    }

    #[test]
    fn crud_and_single_default_constraint() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let repo = SqliteAiConfigRepository::new(db);

        repo.upsert(&sample("c1", true, 100)).unwrap();
        repo.upsert(&sample("c2", true, 200)).unwrap();

        let all = repo.list().unwrap();
        assert_eq!(all.len(), 2);
        // c2 覆盖默认标记，且默认项排最前
        assert_eq!(all[0].id, "c2");
        assert!(all[0].is_default);
        assert_eq!(all[1].id, "c1");
        assert!(!all[1].is_default);

        // 切回 c1 为默认
        let after = repo.set_default("c1").unwrap();
        assert_eq!(after[0].id, "c1");
        assert!(after[0].is_default);
        assert!(!after[1].is_default);
    }

    #[test]
    fn deleting_default_promotes_most_recently_updated() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let repo = SqliteAiConfigRepository::new(db);

        repo.upsert(&sample("c1", true, 100)).unwrap();
        repo.upsert(&sample("c2", false, 200)).unwrap();
        repo.upsert(&sample("c3", false, 300)).unwrap();

        let remaining = repo.delete("c1").unwrap();
        assert_eq!(remaining.len(), 2);
        assert_eq!(remaining[0].id, "c3");
        assert!(remaining[0].is_default);
        assert!(!remaining[1].is_default);
    }

    #[test]
    fn update_status_persists_and_rejects_missing() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let repo = SqliteAiConfigRepository::new(db);

        repo.upsert(&sample("c1", true, 100)).unwrap();
        repo.update_status("c1", ConfigStatus::Ok, 500).unwrap();

        let fetched = repo.get("c1").unwrap().unwrap();
        assert_eq!(fetched.status, ConfigStatus::Ok);
        assert_eq!(fetched.last_tested_at, Some(500));

        assert!(
            repo.update_status("missing", ConfigStatus::Ok, 600)
                .is_err()
        );
        assert!(repo.set_default("missing").is_err());
        assert!(repo.delete("missing").is_err());
    }
}
