use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::DeploymentError;

const DEFAULT_USER_AGENT: &str = "Rustrap-Deployment";
const DEFAULT_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManifestPackage {
    pub name: String,
    pub signature: String,
    pub packed_size: i64,
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManifestFileEntry {
    pub name: String,
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchManifestRequest {
    pub url: String,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

pub fn parse_package_manifest(data: &str) -> Result<Vec<ManifestPackage>, DeploymentError> {
    let mut lines = data.lines();
    let Some(version) = lines.next() else {
        return Err(DeploymentError::InvalidManifest(
            "Unexpected package manifest version: (empty) (expected v0!)".to_string(),
        ));
    };

    if version != "v0" {
        return Err(DeploymentError::InvalidManifest(format!(
            "Unexpected package manifest version: {version} (expected v0!)"
        )));
    }

    let mut packages = Vec::new();
    loop {
        let Some(file_name) = lines.next() else {
            break;
        };
        let Some(signature) = lines.next() else {
            break;
        };
        let Some(raw_packed) = lines.next() else {
            break;
        };
        let Some(raw_size) = lines.next() else {
            break;
        };

        if file_name.is_empty()
            || signature.is_empty()
            || raw_packed.is_empty()
            || raw_size.is_empty()
        {
            break;
        }

        if file_name == "RobloxPlayerLauncher.exe" {
            break;
        }

        let packed_size = raw_packed.parse::<i64>().map_err(|e| {
            DeploymentError::InvalidManifest(format!(
                "Invalid packed size '{raw_packed}' for '{file_name}': {e}"
            ))
        })?;
        let size = raw_size.parse::<i64>().map_err(|e| {
            DeploymentError::InvalidManifest(format!(
                "Invalid size '{raw_size}' for '{file_name}': {e}"
            ))
        })?;

        packages.push(ManifestPackage {
            name: file_name.to_string(),
            signature: signature.to_string(),
            packed_size,
            size,
        });
    }

    Ok(packages)
}

pub fn parse_file_manifest(data: &str) -> Vec<ManifestFileEntry> {
    let mut lines = data.lines();
    let mut entries = Vec::new();

    loop {
        let Some(file_name) = lines.next() else {
            break;
        };
        let Some(signature) = lines.next() else {
            break;
        };

        if file_name.is_empty() || signature.is_empty() {
            break;
        }

        entries.push(ManifestFileEntry {
            name: file_name.to_string(),
            signature: signature.to_string(),
        });
    }

    entries
}

async fn fetch_manifest_text(
    client: &reqwest::Client,
    req: &FetchManifestRequest,
) -> Result<String, DeploymentError> {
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
            .get(&req.url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .send(),
    )
    .await
    .map_err(|_| DeploymentError::Timeout(format!("Timed out connecting to {}", req.url)))?
    .map_err(|e| {
        if e.is_timeout() {
            DeploymentError::Timeout(e.to_string())
        } else {
            DeploymentError::Network(e.to_string())
        }
    })?;

    let status = response.status();
    if !status.is_success() {
        return Err(DeploymentError::HttpStatus {
            status: status.as_u16(),
            message: format!("Manifest endpoint returned HTTP {} ({})", status.as_u16(), req.url),
        });
    }

    tokio::time::timeout(timeout, response.text())
        .await
        .map_err(|_| DeploymentError::Timeout(format!("Timed out reading manifest from {}", req.url)))?
        .map_err(|e| DeploymentError::Network(e.to_string()))
}

pub async fn fetch_package_manifest(
    client: &reqwest::Client,
    req: &FetchManifestRequest,
) -> Result<Vec<ManifestPackage>, DeploymentError> {
    let data = fetch_manifest_text(client, req).await?;
    parse_package_manifest(&data)
}

pub async fn fetch_file_manifest(
    client: &reqwest::Client,
    req: &FetchManifestRequest,
) -> Result<Vec<ManifestFileEntry>, DeploymentError> {
    let data = fetch_manifest_text(client, req).await?;
    Ok(parse_file_manifest(&data))
}
