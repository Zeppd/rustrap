use thiserror::Error;

#[derive(Debug, Error)]
pub enum RobloxApiError {
    #[error("Request was cancelled")]
    Cancelled,

    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    #[error("Invalid HTTP response: {0}")]
    InvalidHttpResponse(String),

    #[error("HTTP error {status}: {message}")]
    HttpStatus { status: u16, message: String },

    #[error("Network error: {0}")]
    Network(String),

    #[error("Request timed out: {0}")]
    Timeout(String),

    #[error("Invalid JSON response: {0}")]
    InvalidJson(String),
}

impl RobloxApiError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::InvalidRequest(_) => "invalid_request",
            Self::InvalidHttpResponse(_) => "invalid_http_response",
            Self::HttpStatus { .. } => "http_status",
            Self::Network(_) => "network_error",
            Self::Timeout(_) => "timeout",
            Self::InvalidJson(_) => "invalid_json",
        }
    }
}
