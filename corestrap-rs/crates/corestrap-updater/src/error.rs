use thiserror::Error;

#[derive(Debug, Error)]
pub enum UpdaterError {
    #[error("Invalid version string '{0}'")]
    InvalidVersion(String),

    #[error("Invalid update asset name '{0}'")]
    InvalidAssetName(String),

    #[error("HTTP error ({status:?}): {message}")]
    Http {
        status: Option<u16>,
        message: String,
    },

    #[error("Request timed out: {0}")]
    Timeout(String),

    #[error("Invalid JSON response: {0}")]
    InvalidJson(String),

    #[error("SHA256SUMS.txt does not contain a valid SHA-256 entry for {0}")]
    ChecksumMissing(String),

    #[error("SHA-256 checksum mismatch for {asset}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        asset: String,
        expected: String,
        actual: String,
    },

    #[error("Incomplete update download: expected {expected} bytes, got {actual} bytes")]
    IncompleteDownload { expected: u64, actual: u64 },

    #[error("Update download cancelled")]
    Cancelled,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl UpdaterError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidVersion(_) => "invalid_version",
            Self::InvalidAssetName(_) => "invalid_asset_name",
            Self::Http { .. } => "http_error",
            Self::Timeout(_) => "timeout",
            Self::InvalidJson(_) => "invalid_json",
            Self::ChecksumMissing(_) => "checksum_missing",
            Self::ChecksumMismatch { .. } => "checksum_mismatch",
            Self::IncompleteDownload { .. } => "incomplete_download",
            Self::Cancelled => "cancelled",
            Self::Io(_) => "io_error",
        }
    }
}
