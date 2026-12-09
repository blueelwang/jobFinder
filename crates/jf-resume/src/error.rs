//! 简历抽取与解析错误定义。

use thiserror::Error;

/// 简历抽取与解析过程中的错误类型。
#[derive(Debug, Error)]
pub enum ResumeError {
    #[error("简历内容为空")]
    EmptyInput,
    #[error("不支持的简历格式: {0}")]
    UnsupportedFormat(String),
    #[error("读取简历文件失败: {0}")]
    Io(String),
    #[error("解析简历内容失败: {0}")]
    Parse(String),
}
