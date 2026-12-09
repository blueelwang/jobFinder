//! SQLite 连接管理与自动迁移（ARCHITECTURE 第 8 节）。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jf_core::{CoreError, CoreResult};
use rusqlite::Connection;

const MIGRATIONS: &[(i32, &str)] = &[
    (1, include_str!("../migrations/0001_ai_configs.sql")),
    (2, include_str!("../migrations/0002_core_tables.sql")),
    (3, include_str!("../migrations/0003_ai_config_protocol.sql")),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageConfig {
    pub db_path: PathBuf,
}

impl StorageConfig {
    pub fn new(db_path: impl Into<PathBuf>) -> Self {
        Self {
            db_path: db_path.into(),
        }
    }
}

/// 线程安全的本地 SQLite 数据库句柄。
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    /// 打开或创建本地 SQLite 文件并自动执行迁移。
    pub fn open(path: &Path) -> CoreResult<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| CoreError::Storage(e.to_string()))?;
        }
        let conn = Connection::open(path).map_err(|e| CoreError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    /// 内存 SQLite，用于测试。
    pub fn open_in_memory() -> CoreResult<Self> {
        let conn = Connection::open_in_memory().map_err(|e| CoreError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    fn init(mut conn: Connection) -> CoreResult<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| CoreError::Storage(e.to_string()))?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| CoreError::Storage(e.to_string()))?;

        migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub(crate) fn with_conn<T>(
        &self,
        f: impl FnOnce(&mut Connection) -> CoreResult<T>,
    ) -> CoreResult<T> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| CoreError::Storage("database lock poisoned".into()))?;
        f(&mut guard)
    }
}

fn migrate(conn: &mut Connection) -> CoreResult<()> {
    let current: i32 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| CoreError::Storage(e.to_string()))?;

    for &(version, sql) in MIGRATIONS {
        if version > current {
            let tx = conn
                .transaction()
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            tx.execute_batch(sql)
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            tx.pragma_update(None, "user_version", version)
                .map_err(|e| CoreError::Storage(e.to_string()))?;
            tx.commit().map_err(|e| CoreError::Storage(e.to_string()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_is_idempotent() {
        let dir = std::env::temp_dir().join(format!(
            "jf-storage-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let db_path = dir.join("jobfinder.sqlite");

        {
            let db = Database::open(&db_path).expect("first open");
            let v: i32 = db
                .with_conn(|c| {
                    c.pragma_query_value(None, "user_version", |row| row.get(0))
                        .map_err(|e| CoreError::Storage(e.to_string()))
                })
                .unwrap();
            assert_eq!(v, 3);
        }

        // 第二次打开应幂等通过
        Database::open(&db_path).expect("second open");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
