use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use futures_util::StreamExt;
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::cancel::CancelToken;
use crate::md5_util::{bytes_to_hex_lower, md5_file};

fn default_max_retries() -> u32 {
    5
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DownloadRequest {
    pub url: String,
    pub download_path: String,
    #[serde(default)]
    pub roblox_cache_path: Option<String>,
    pub expected_md5: String,
    #[serde(default)]
    pub packed_size: u64,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default)]
    pub http_fallback: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct DownloadResult {
    pub status: String,
    pub bytes_downloaded: u64,
    pub md5: String,
}

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("Download was cancelled")]
    Cancelled,
    #[error("Failed to verify download of {url}: expected hash {expected}, got hash {actual}")]
    ChecksumFailed {
        url: String,
        expected: String,
        actual: String,
    },
    #[error("HTTP error downloading {url}: {message}")]
    HttpError { url: String, message: String },
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
}

impl DownloadError {
    pub fn code(&self) -> &'static str {
        match self {
            DownloadError::Cancelled => "cancelled",
            DownloadError::ChecksumFailed { .. } => "checksum_failed",
            DownloadError::HttpError { .. } => "http_error",
            DownloadError::IoError(_) => "io_error",
            DownloadError::InvalidInput(_) => "invalid_input",
        }
    }
}

pub async fn download_package<F>(
    client: &reqwest::Client,
    req: &DownloadRequest,
    cancel: Option<&CancelToken>,
    progress_cb: Option<F>,
) -> Result<DownloadResult, DownloadError>
where
    F: Fn(i64, u64) + Send + Sync,
{
    let total_counter = Arc::new(AtomicI64::new(0));
    download_package_with_counter(
        client,
        req,
        cancel,
        total_counter,
        progress_cb.as_ref().map(|f| f as &(dyn Fn(i64, u64) + Send + Sync)),
    )
    .await
}

async fn download_package_with_counter(
    client: &reqwest::Client,
    req: &DownloadRequest,
    cancel: Option<&CancelToken>,
    total_counter: Arc<AtomicI64>,
    progress_cb: Option<&(dyn Fn(i64, u64) + Send + Sync)>,
) -> Result<DownloadResult, DownloadError> {
    if req.url.trim().is_empty() {
        return Err(DownloadError::InvalidInput("url cannot be empty".into()));
    }
    if req.download_path.trim().is_empty() {
        return Err(DownloadError::InvalidInput("download_path cannot be empty".into()));
    }
    if req.expected_md5.trim().is_empty() {
        return Err(DownloadError::InvalidInput("expected_md5 cannot be empty".into()));
    }

    let is_cancelled = || cancel.map(|c| c.is_cancelled()).unwrap_or(false);
    let report = |delta: i64| {
        let new_total = total_counter.fetch_add(delta, Ordering::SeqCst) + delta;
        let clamped = if new_total < 0 { 0 } else { new_total as u64 };
        if let Some(cb) = progress_cb {
            cb(delta, clamped);
        }
    };

    if is_cancelled() {
        return Err(DownloadError::Cancelled);
    }

    let expected = req.expected_md5.trim().to_ascii_lowercase();
    let download_path = Path::new(&req.download_path);

    if let Some(parent) = download_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| DownloadError::IoError(e.to_string()))?;
        }
    }

    // 1. Check existing cached package
    if download_path.exists() {
        let path_buf = download_path.to_path_buf();
        let actual = tokio::task::spawn_blocking(move || md5_file(&path_buf))
            .await
            .map_err(|e| DownloadError::IoError(e.to_string()))?
            .map_err(|e| DownloadError::IoError(e.to_string()))?;

        if actual == expected {
            if req.packed_size > 0 {
                report(req.packed_size as i64);
            }
            return Ok(DownloadResult {
                status: "cached".to_string(),
                bytes_downloaded: req.packed_size,
                md5: actual,
            });
        } else {
            let _ = fs::remove_file(download_path).await;
        }
    } else if let Some(ref cache_str) = req.roblox_cache_path {
        // 2. Try copying from stock Roblox Downloads cache if present and valid
        let cache_path = Path::new(cache_str);
        if !cache_str.is_empty() && cache_path.exists() {
            if fs::copy(cache_path, download_path).await.is_ok() {
                let path_buf = download_path.to_path_buf();
                let verified = tokio::task::spawn_blocking(move || md5_file(&path_buf))
                    .await
                    .ok()
                    .and_then(|r| r.ok());

                if let Some(actual) = verified {
                    if actual == expected {
                        if req.packed_size > 0 {
                            report(req.packed_size as i64);
                        }
                        return Ok(DownloadResult {
                            status: "copied_from_roblox".to_string(),
                            bytes_downloaded: req.packed_size,
                            md5: actual,
                        });
                    }
                }

                // Corrupted cache copy; delete and fall through to download
                let _ = fs::remove_file(download_path).await;
            }
        }
    }

    // 3. Download loop with retries and optional HTTPS -> HTTP fallback
    let max_tries = if req.max_retries == 0 { 1 } else { req.max_retries };
    let mut current_url = req.url.clone();

    for attempt in 1..=max_tries {
        if is_cancelled() {
            return Err(DownloadError::Cancelled);
        }

        let mut bytes_read: u64 = 0;

        let attempt_result: Result<String, DownloadError> = async {
            let response = client
                .get(&current_url)
                .send()
                .await
                .map_err(|e| DownloadError::HttpError {
                    url: current_url.clone(),
                    message: e.to_string(),
                })?;

            let response = response
                .error_for_status()
                .map_err(|e| DownloadError::HttpError {
                    url: current_url.clone(),
                    message: e.to_string(),
                })?;

            let mut file = File::create(download_path)
                .await
                .map_err(|e| DownloadError::IoError(e.to_string()))?;

            let mut hasher = Md5::new();
            let mut stream = response.bytes_stream();

            while let Some(chunk_res) = stream.next().await {
                if is_cancelled() {
                    return Err(DownloadError::Cancelled);
                }

                let chunk = chunk_res.map_err(|e| DownloadError::HttpError {
                    url: current_url.clone(),
                    message: e.to_string(),
                })?;

                let len = chunk.len() as u64;
                file.write_all(&chunk)
                    .await
                    .map_err(|e| DownloadError::IoError(e.to_string()))?;

                hasher.update(&chunk);
                bytes_read += len;
                if len > 0 {
                    report(len as i64);
                }
            }

            file.flush()
                .await
                .map_err(|e| DownloadError::IoError(e.to_string()))?;
            drop(file);

            let actual = bytes_to_hex_lower(&hasher.finalize());
            if actual != expected {
                return Err(DownloadError::ChecksumFailed {
                    url: current_url.clone(),
                    expected: expected.clone(),
                    actual,
                });
            }

            Ok(actual)
        }
        .await;

        match attempt_result {
            Ok(md5) => {
                return Ok(DownloadResult {
                    status: "downloaded".to_string(),
                    bytes_downloaded: bytes_read,
                    md5,
                });
            }
            Err(err) => {
                // Always clean up partial/corrupted file and rollback reported bytes
                let _ = fs::remove_file(download_path).await;
                if bytes_read > 0 {
                    report(-(bytes_read as i64));
                }

                match err {
                    DownloadError::Cancelled => return Err(DownloadError::Cancelled),
                    DownloadError::ChecksumFailed { .. } => return Err(err),
                    other => {
                        if attempt >= max_tries {
                            return Err(other);
                        }

                        if req.http_fallback
                            && matches!(other, DownloadError::IoError(_) | DownloadError::HttpError { .. })
                            && current_url.starts_with("https://")
                        {
                            current_url = current_url.replacen("https://", "http://", 1);
                        }
                    }
                }
            }
        }
    }

    Err(DownloadError::HttpError {
        url: current_url,
        message: "Exhausted retry attempts".into(),
    })
}

pub async fn download_packages_batch<F>(
    client: Arc<reqwest::Client>,
    requests: Vec<DownloadRequest>,
    max_concurrency: usize,
    cancel: Option<CancelToken>,
    progress_cb: Option<F>,
) -> Result<Vec<DownloadResult>, DownloadError>
where
    F: Fn(i64, u64) + Send + Sync + 'static,
{
    let concurrency = max_concurrency.max(1);
    let semaphore = Arc::new(Semaphore::new(concurrency));
    let total_counter = Arc::new(AtomicI64::new(0));
    let cb_arc: Option<Arc<dyn Fn(i64, u64) + Send + Sync>> =
        progress_cb.map(|f| Arc::new(f) as Arc<dyn Fn(i64, u64) + Send + Sync>);

    let total_count = requests.len();
    let mut join_set = JoinSet::new();

    for (idx, req) in requests.into_iter().enumerate() {
        let sem = Arc::clone(&semaphore);
        let cli = Arc::clone(&client);
        let cancel_clone = cancel.clone();
        let counter = Arc::clone(&total_counter);
        let cb = cb_arc.clone();

        join_set.spawn(async move {
            let _permit = sem
                .acquire()
                .await
                .map_err(|e| DownloadError::IoError(e.to_string()))?;

            let res = download_package_with_counter(
                &cli,
                &req,
                cancel_clone.as_ref(),
                counter,
                cb.as_deref(),
            )
            .await;

            Ok::<(usize, Result<DownloadResult, DownloadError>), DownloadError>((idx, res))
        });
    }

    let mut ordered: Vec<Option<DownloadResult>> = vec![None; total_count];
    while let Some(joined) = join_set.join_next().await {
        let (idx, res) = joined
            .map_err(|e| DownloadError::IoError(e.to_string()))??;
        ordered[idx] = Some(res?);
    }

    Ok(ordered.into_iter().flatten().collect())
}
