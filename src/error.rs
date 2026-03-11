use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("Provider error: {0}")]
    Provider(String),

    #[error("Tool error [{tool}]: {message}")]
    Tool { tool: String, message: String },

    #[error("Safety violation: {0}")]
    Safety(String),

    #[error("Config error: {0}")]
    Config(String),

    #[error("Aborted")]
    #[allow(dead_code)]
    Aborted,

    #[error("Cancelled by user")]
    Cancelled,

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, AgentError>;
