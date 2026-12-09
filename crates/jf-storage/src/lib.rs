//! 本地存储层（ARCHITECTURE 第 8 节）。
//!
//! M0 阶段预留存储配置结构；M1 接入 rusqlite（bundled）与迁移脚本。

use std::path::PathBuf;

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
