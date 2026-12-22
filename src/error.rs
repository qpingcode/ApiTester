use crate::model::{ErrorKind, Failure};
use std::fmt;

/// A failure the UI can caption: a kind, the field it concerns and a detail message.
#[derive(Debug, Clone)]
pub struct AppError {
    pub kind: ErrorKind,
    pub field: String,
    pub detail: String,
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn new(kind: ErrorKind) -> Self {
        Self { kind, field: String::new(), detail: String::new() }
    }

    pub fn field(kind: ErrorKind, field: impl Into<String>) -> Self {
        Self { kind, field: field.into(), detail: String::new() }
    }

    pub fn detail(kind: ErrorKind, field: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { kind, field: field.into(), detail: detail.into() }
    }

    pub fn storage(detail: impl fmt::Display) -> Self {
        Self::detail(ErrorKind::Storage, "", detail.to_string())
    }

    /// The message, which falls back to the kind name like the original `Error(detail || kind)`.
    pub fn message(&self) -> String {
        if self.detail.is_empty() { kind_name(self.kind) } else { self.detail.clone() }
    }

    pub fn to_failure(&self) -> Failure {
        Failure { kind: self.kind, field: Some(self.field.clone()), detail: Some(self.message()) }
    }
}

pub fn kind_name(kind: ErrorKind) -> String {
    serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::storage(error)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(error: serde_json::Error) -> Self {
        Self::storage(error)
    }
}
