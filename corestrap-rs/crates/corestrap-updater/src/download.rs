use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use corestrap_downloader::CancelToken;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::checksum::{bytes_to_hex_lower, parse_expected_sha256, sha256_file};
use crate::error::UpdaterError;

const DEFAULT_USER_AGENT: &str = "Rustrap-Updater";
const DEFAULT_HEADER_TIMEOUT_SECS: u64 = 30;
const DEFAULT_STALL_TIMEOUT_SECS: u64 = 60;
const DEFAULT_OVERALL_TIMEOUT_SECS: u64 = 900;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadUpdateRequest {
    pub tag_name: String,
    pub asset_name: String,
    pub download_url: String,
    #[serde(default)]
    pub expected_size: u64,
    #[serde(default)]
    pub checksum_url: Option<String>,
    pub dest_dir: String,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub header_timeout_secs: Option<u64>,
    #[serde(default)]
    pub stall_timeout_secs: Option<u64>,
    #[serde(default)]
    pub overall_timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadUpdateResult {
    pub file_path: String,
    pub status: String,
    pub bytes_total: u64,
    pub sha256: Option<String>,
    pub sha256_verified: bool,
    pub logs: Vec<String>,
}

fn validate_asset_name(asset_name: &str) -> Result<(), UpdaterError> {
    let trimmed = asset_name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err(UpdaterError::InvalidAssetName(asset_name.to_string()));
    }

    let mut components = Path::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(UpdaterError::InvalidAssetName(asset_name.to_string())),
    }
}

fn is_cancelled(cancel_token: Option<&CancelToken>) -> bool {
    cancel_token.map(CancelToken::is_cancelled).unwrap_or(false)
}

async fn fetch_expected_sha256(
    client: &reqwest::Client,
    req: &DownloadUpdateRequest,
    user_agent: &str,
    timeout: Duration,
    cancel_token: Option<&CancelToken>,
    logs: &mut Vec<String>,
) -> Result<Option<String>, UpdaterError> {
    let checksum_url = req
        .checksum_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let Some(url) = checksum_url else {
        logs.push(format!(
            "No SHA256SUMS.txt asset found for {}; skipping SHA-256 verification",
            req.tag_name
        ));
        return Ok(None);
    };

    if is_cancelled(cancel_token) {
        return Err(UpdaterError::Cancelled);
    }

    let response = tokio::time::timeout(
        timeout,
        client
            .get(url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .send(),
    )
    .await
    .map_err(|_| UpdaterError::Timeout(format!("Timed out downloading {url}")))?
    .map_err(|e| UpdaterError::Http {
        status: e.status().map(|s| s.as_u16()),
        message: e.to_string(),
    })?;

    let status = response.status();
    if !status.is_success() {
        return Err(UpdaterError::Http {
            status: Some(status.as_u16()),
            message: format!("Checksum endpoint returned HTTP {status}"),
        });
    }

    let content = tokio::time::timeout(timeout, response.text())
        .await
        .map_err(|_| UpdaterError::Timeout("Timed out reading SHA256SUMS.txt".to_string()))?
        .map_err(|e| UpdaterError::Http {
            status: e.status().map(|s| s.as_u16()),
            message: e.to_string(),
        })?;

    match parse_expected_sha256(&content, &req.asset_name) {
        Some(hash) => Ok(Some(hash)),
        None => Err(UpdaterError::ChecksumMissing(req.asset_name.clone())),
    }
}

async fn cleanup_part_file(part_path: &Path) {
    let _ = tokio::fs::remove_file(part_path).await;
}

pub async fn download_update<F>(
    client: &reqwest::Client,
    req: &DownloadUpdateRequest,
    cancel_token: Option<&CancelToken>,
    mut on_progress: Option<F>,
) -> Result<DownloadUpdateResult, UpdaterError>
where
    F: FnMut(u64, u64),
{
    validate_asset_name(&req.asset_name)?;

    let asset_name = req.asset_name.trim();
    let user_agent = req
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);

    let header_timeout = Duration::from_secs(
        req.header_timeout_secs
            .unwrap_or(DEFAULT_HEADER_TIMEOUT_SECS)
            .max(1),
    );
    let stall_timeout = Duration::from_secs(
        req.stall_timeout_secs
            .unwrap_or(DEFAULT_STALL_TIMEOUT_SECS)
            .max(1),
    );
    let overall_timeout = Duration::from_secs(
        req.overall_timeout_secs
            .unwrap_or(DEFAULT_OVERALL_TIMEOUT_SECS)
            .max(1),
    );

    let mut logs = Vec::new();

    tokio::fs::create_dir_all(&req.dest_dir).await?;

    let download_path = Path::new(&req.dest_dir).join(asset_name);
    let part_path = PathBuf::from(format!("{}.part", download_path.display()));

    let expected_sha256 =
        fetch_expected_sha256(client, req, user_agent, header_timeout, cancel_token, &mut logs)
            .await?;

    // Check existing cached file before downloading
    if let Ok(meta) = tokio::fs::metadata(&download_path).await {
        let cached_len = meta.len();
        if req.expected_size > 0 && cached_len != req.expected_size {
            logs.push(format!(
                "Cached update size mismatch (expected {} bytes, got {} bytes); re-downloading",
                req.expected_size, cached_len
            ));
            let _ = tokio::fs::remove_file(&download_path).await;
        } else if let Some(ref expected) = expected_sha256 {
            let cached_sha = sha256_file(&download_path).await?;
            if cached_sha.eq_ignore_ascii_case(expected) {
                logs.push(format!("Cached update passed SHA-256 verification ({cached_sha})"));
                if let Some(ref mut cb) = on_progress {
                    cb(cached_len, cached_len);
                }
                return Ok(DownloadUpdateResult {
                    file_path: download_path.to_string_lossy().into_owned(),
                    status: "cached".to_string(),
                    bytes_total: cached_len,
                    sha256: Some(cached_sha),
                    sha256_verified: true,
                    logs,
                });
            } else {
                logs.push(format!(
                    "Cached update failed SHA-256 verification (expected {expected}, got {cached_sha}); re-downloading"
                ));
                let _ = tokio::fs::remove_file(&download_path).await;
            }
        } else {
            logs.push(format!("Reusing cached update ({cached_len} bytes)"));
            if let Some(ref mut cb) = on_progress {
                cb(cached_len, cached_len);
            }
            return Ok(DownloadUpdateResult {
                file_path: download_path.to_string_lossy().into_owned(),
                status: "cached".to_string(),
                bytes_total: cached_len,
                sha256: None,
                sha256_verified: false,
                logs,
            });
        }
    }

    if is_cancelled(cancel_token) {
        return Err(UpdaterError::Cancelled);
    }

    logs.push(format!("Downloading {}...", req.tag_name));

    let download_res: Result<(u64, String), UpdaterError> = async {
        let response = tokio::time::timeout(
            header_timeout,
            client
                .get(&req.download_url)
                .header(reqwest::header::USER_AGENT, user_agent)
                .send(),
        )
        .await
        .map_err(|_| UpdaterError::Timeout(format!("Timed out connecting to {}", req.download_url)))?
        .map_err(|e| UpdaterError::Http {
            status: e.status().map(|s| s.as_u16()),
            message: e.to_string(),
        })?;

        let status = response.status();
        if !status.is_success() {
            return Err(UpdaterError::Http {
                status: Some(status.as_u16()),
                message: format!("Update download endpoint returned HTTP {status}"),
            });
        }

        let expected_size = response.content_length().unwrap_or(req.expected_size);
        if let Some(ref mut cb) = on_progress {
            cb(0, expected_size);
        }

        let mut file = tokio::fs::File::create(&part_path).await?;
        let mut hasher = Sha256::new();
        let mut stream = response.bytes_stream();
        let mut total_read: u64 = 0;
        let deadline = Instant::now() + overall_timeout;

        loop {
            if is_cancelled(cancel_token) {
                return Err(UpdaterError::Cancelled);
            }

            let now = Instant::now();
            if now >= deadline {
                return Err(UpdaterError::Timeout(
                    "Overall update download timeout exceeded".to_string(),
                ));
            }
            let wait_for = (deadline - now).min(stall_timeout);

            let next_chunk = tokio::time::timeout(wait_for, stream.next())
                .await
                .map_err(|_| UpdaterError::Timeout("Update download stalled".to_string()))?;

            let Some(chunk_res) = next_chunk else {
                break;
            };

            let chunk = chunk_res.map_err(|e| UpdaterError::Http {
                status: e.status().map(|s| s.as_u16()),
                message: e.to_string(),
            })?;

            if is_cancelled(cancel_token) {
                return Err(UpdaterError::Cancelled);
            }

            file.write_all(&chunk).await?;
            hasher.update(&chunk);
            total_read += chunk.len() as u64;

            if let Some(ref mut cb) = on_progress {
                cb(total_read, expected_size);
            }
        }

        file.flush().await?;
        drop(file);

        if expected_size > 0 && total_read != expected_size {
            return Err(UpdaterError::IncompleteDownload {
                expected: expected_size,
                actual: total_read,
            });
        }

        let actual_sha256 = bytes_to_hex_lower(&hasher.finalize());
        if let Some(ref expected) = expected_sha256 {
            if !actual_sha256.eq_ignore_ascii_case(expected) {
                return Err(UpdaterError::ChecksumMismatch {
                    asset: asset_name.to_string(),
                    expected: expected.clone(),
                    actual: actual_sha256,
                });
            }
        }

        Ok((total_read, actual_sha256))
    }
    .await;

    let (total_read, actual_sha256) = match download_res {
        Ok(res) => res,
        Err(err) => {
            cleanup_part_file(&part_path).await;
            return Err(err);
        }
    };

    if let Err(err) = tokio::fs::rename(&part_path, &download_path).await {
        if download_path.exists() {
            let _ = tokio::fs::remove_file(&download_path).await;
            if let Err(retry_err) = tokio::fs::rename(&part_path, &download_path).await {
                cleanup_part_file(&part_path).await;
                return Err(UpdaterError::Io(retry_err));
            }
        } else {
            cleanup_part_file(&part_path).await;
            return Err(UpdaterError::Io(err));
        }
    }

    let verified = expected_sha256.is_some();
    if verified {
        logs.push(format!(
            "Verified SHA-256 checksum for {asset_name}: {actual_sha256}"
        ));
    }

    Ok(DownloadUpdateResult {
        file_path: download_path.to_string_lossy().into_owned(),
        status: "downloaded".to_string(),
        bytes_total: total_read,
        sha256: Some(actual_sha256),
        sha256_verified: verified,
        logs,
    })
}
