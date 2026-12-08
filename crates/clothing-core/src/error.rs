use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("no project is open")]
    NoProject,
    #[error("not a project folder: {0}")]
    NotAProject(String),
    #[error("a file or folder already exists: {0}")]
    AlreadyExists(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("operation cancelled")]
    Cancelled,
    #[error("project was created by a newer version (format {0})")]
    UnsupportedVersion(u32),
}

impl CoreError {
    pub fn io(path: impl AsRef<std::path::Path>, source: std::io::Error) -> Self {
        CoreError::Io {
            path: path.as_ref().display().to_string(),
            source,
        }
    }

    /// Stable machine readable code (used by UI and MCP).
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::Io { .. } => "io",
            CoreError::Db(_) => "database",
            CoreError::Json(_) => "json",
            CoreError::NoProject => "no_project",
            CoreError::NotAProject(_) => "not_a_project",
            CoreError::AlreadyExists(_) => "already_exists",
            CoreError::Invalid(_) => "invalid_input",
            CoreError::NotFound(_) => "not_found",
            CoreError::Cancelled => "cancelled",
            CoreError::UnsupportedVersion(_) => "unsupported_version",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorDto {
    pub code: String,
    pub message: String,
}

impl From<&CoreError> for ErrorDto {
    fn from(e: &CoreError) -> Self {
        ErrorDto {
            code: e.code().into(),
            message: e.to_string(),
        }
    }
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;
