use std::fmt;

pub type QscResult<T> = Result<T, QscError>;

#[derive(Debug, Clone, PartialEq)]
pub enum QscError {
    InvalidArgument(String),
    AllocationFailed(String),
}

impl QscError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidArgument(message.into())
    }

    pub fn allocation(message: impl Into<String>) -> Self {
        Self::AllocationFailed(message.into())
    }
}

impl fmt::Display for QscError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArgument(message) => write!(f, "{message}"),
            Self::AllocationFailed(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for QscError {}
