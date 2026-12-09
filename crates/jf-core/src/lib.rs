//! JobFinder 核心层。
//!
//! 约束：本 crate 不依赖任何其他内部 crate、Tauri 或异步运行时，
//! 只包含领域模型、端口（trait）定义、用例与纯函数算法，
//! 以保证可在任何平台（桌面 / 移动 / 命令行）复用。

pub mod ai;
pub mod domain;
pub mod error;
pub mod features;
pub mod matching;
pub mod ports;
pub mod profile;

pub use error::{CoreError, CoreResult};
