use thiserror::Error;

/// 跨层传递的错误。`code()` 为稳定的机器可读码，UI 据此展示人话提示。
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl CoreError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "core.not_found",
            Self::InvalidInput(_) => "core.invalid_input",
            Self::Storage(_) => "core.storage",
            Self::Internal(_) => "core.internal",
        }
    }
}

pub type CoreResult<T> = Result<T, CoreError>;
