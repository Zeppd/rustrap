use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};

use crate::error::UpdaterError;
use crate::version::compare_versions;

const DEFAULT_REPOSITORY: &str = "Zeppd/rustrap";
const DEFAULT_USER_AGENT: &str = "Rustrap-Updater";
const DEFAULT_TIMEOUT_SECS: u64 = 30;

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    let opt = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub body: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub created_at: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckUpdateRequest {
    pub current_version: String,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub api_url: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckUpdateResult {
    pub update_available: bool,
    pub comparison: i32,
    pub release: ReleaseInfo,
    pub selected_asset: Option<ReleaseAsset>,
    pub checksum_asset: Option<ReleaseAsset>,
}

pub fn select_release_asset(assets: &[ReleaseAsset]) -> Option<ReleaseAsset> {
    if assets.is_empty() {
        return None;
    }

    assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        .cloned()
        .or_else(|| assets.first().cloned())
}

pub fn select_checksum_asset(assets: &[ReleaseAsset]) -> Option<ReleaseAsset> {
    assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .cloned()
}

pub async fn check_for_update(
    client: &reqwest::Client,
    req: &CheckUpdateRequest,
) -> Result<CheckUpdateResult, UpdaterError> {
    let url = match req.api_url.as_deref().map(str::trim) {
        Some(custom) if !custom.is_empty() => custom.to_string(),
        _ => {
            let repo = req
                .repository
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(DEFAULT_REPOSITORY);
            format!("https://api.github.com/repos/{repo}/releases/latest")
        }
    };

    let user_agent = req
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);

    let timeout = Duration::from_secs(req.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS).max(1));

    let response = tokio::time::timeout(
        timeout,
        client
            .get(&url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send(),
    )
    .await
    .map_err(|_| UpdaterError::Timeout(format!("Timed out checking {url}")))?
    .map_err(|e| UpdaterError::Http {
        status: e.status().map(|s| s.as_u16()),
        message: e.to_string(),
    })?;

    let status = response.status();
    if !status.is_success() {
        return Err(UpdaterError::Http {
            status: Some(status.as_u16()),
            message: format!("GitHub release endpoint returned HTTP {status}"),
        });
    }

    let body_text = tokio::time::timeout(timeout, response.text())
        .await
        .map_err(|_| UpdaterError::Timeout("Timed out reading GitHub release response".to_string()))?
        .map_err(|e| UpdaterError::Http {
            status: e.status().map(|s| s.as_u16()),
            message: e.to_string(),
        })?;

    let release: ReleaseInfo =
        serde_json::from_str(&body_text).map_err(|e| UpdaterError::InvalidJson(e.to_string()))?;

    let comparison = compare_versions(&req.current_version, &release.tag_name)?;
    let selected_asset = select_release_asset(&release.assets);
    let checksum_asset = select_checksum_asset(&release.assets);

    Ok(CheckUpdateResult {
        update_available: comparison < 0,
        comparison,
        release,
        selected_asset,
        checksum_asset,
    })
}
