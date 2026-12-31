use thiserror::Error;

#[derive(Debug, Error)]
pub enum FilesError {
    #[error("Invalid archive: {0}")]
    InvalidArchive(String),

    #[error("Invalid backup: {0}")]
    InvalidBackup(String),

    #[error("Invalid JSON in backup file: {0}")]
    InvalidJson(String),

    #[error("Archive engine error: {0}")]
    Downloader(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl FilesError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidArchive(_) => "invalid_archive",
            Self::InvalidBackup(_) => "invalid_backup",
            Self::InvalidJson(_) => "invalid_json",
            Self::Downloader(_) => "downloader_error",
            Self::Io(_) => "io_error",
        }
    }
}
