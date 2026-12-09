//! 本地存储层（ARCHITECTURE 第 8 节）。

pub mod ai_config_repo;
pub mod db;
pub mod repos;

pub use ai_config_repo::SqliteAiConfigRepository;
pub use db::{Database, StorageConfig};
pub use repos::{
    SqliteAnalysisRepository, SqliteJobRepository, SqliteProfileRepository, SqliteQuizRepository,
    SqliteSkillMapRepository,
};
