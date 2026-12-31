use thiserror::Error;

#[derive(Debug, Error)]
pub enum DeploymentError {
    #[error("Invalid channel response (HTTP {status}): {message}")]
    InvalidChannel { status: u16, message: String },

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

    #[error("Invalid manifest: {0}")]
    InvalidManifest(String),
}

impl DeploymentError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidChannel { status: 401, .. } => "invalid_channel_401",
            Self::InvalidChannel { status: 403, .. } => "invalid_channel_403",
            Self::InvalidChannel { status: 404, .. } => "invalid_channel_404",
            Self::InvalidChannel { .. } => "invalid_channel",
            Self::InvalidHttpResponse(_) => "invalid_http_response",
            Self::HttpStatus { .. } => "http_status",
            Self::Network(_) => "network_error",
            Self::Timeout(_) => "timeout",
            Self::InvalidJson(_) => "invalid_json",
            Self::InvalidManifest(_) => "invalid_manifest",
        }
    }
}
