//! JobFinder AI 网关（PRD 4.1，ARCHITECTURE 第 6 节）。
//!
//! M0 阶段包含：服务商配置表、错误分类。协议适配器与提示词在 M1 实现。

pub mod error;
pub mod registry;

pub use error::AiErrorKind;
pub use registry::{Group, Priority, Protocol, ProviderInfo, Registry};
