use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use crate::error::DeploymentError;

pub const DEFAULT_CHANNEL: &str = "production";
pub const VERSION_STUDIO_HASH: &str = "version-012732894899482c";

const DEFAULT_USER_AGENT: &str = "Rustrap-Deployment";
const DEFAULT_PER_REQUEST_TIMEOUT_SECS: u64 = 30;

const DEFAULT_MIRRORS: &[(&str, u64)] = &[
    ("https://setup.rbxcdn.com", 0),
    ("https://setup-aws.rbxcdn.com", 2000),
    ("https://setup-ak.rbxcdn.com", 2000),
    ("https://roblox-setup.cachefly.net", 2000),
    ("https://s3.amazonaws.com/setup.roblox.com", 4000),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirrorCandidate {
    pub url: String,
    #[serde(default)]
    pub priority_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProbeMirrorsRequest {
    #[serde(default)]
    pub mirrors: Option<Vec<MirrorCandidate>>,
    #[serde(default)]
    pub expected_version_studio: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub per_request_timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeMirrorsResult {
    pub base_url: String,
    pub logs: Vec<String>,
}

pub fn default_mirrors() -> Vec<MirrorCandidate> {
    DEFAULT_MIRRORS
        .iter()
        .map(|(url, priority_ms)| MirrorCandidate {
            url: (*url).to_string(),
            priority_ms: *priority_ms,
        })
        .collect()
}

async fn probe_single_mirror(
    client: reqwest::Client,
    url: String,
    priority_ms: u64,
    expected: String,
    user_agent: String,
    timeout: Duration,
) -> Result<String, DeploymentError> {
    if priority_ms > 0 {
        tokio::time::sleep(Duration::from_millis(priority_ms)).await;
    }

    let trimmed_url = url.trim_end_matches('/').to_string();
    let probe_url = format!("{trimmed_url}/versionStudio");

    let response = tokio::time::timeout(
        timeout,
        client
            .get(&probe_url)
            .header(reqwest::header::USER_AGENT, &user_agent)
            .send(),
    )
    .await
    .map_err(|_| DeploymentError::Timeout(format!("Timed out connecting to {probe_url}")))?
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
            message: format!("Response status code does not indicate success: {} ({probe_url})", status.as_u16()),
        });
    }

    let content = tokio::time::timeout(timeout, response.text())
        .await
        .map_err(|_| DeploymentError::Timeout(format!("Timed out reading response from {probe_url}")))?
        .map_err(|e| DeploymentError::Network(e.to_string()))?;

    if content != expected {
        return Err(DeploymentError::InvalidHttpResponse(format!(
            "versionStudio response does not match (expected \"{expected}\", got \"{content}\")"
        )));
    }

    Ok(trimmed_url)
}

pub async fn probe_optimal_mirror(
    client: &reqwest::Client,
    req: &ProbeMirrorsRequest,
) -> Result<ProbeMirrorsResult, DeploymentError> {
    let mirrors = match req.mirrors.as_ref() {
        Some(list) if !list.is_empty() => list.clone(),
        _ => default_mirrors(),
    };

    let expected = req
        .expected_version_studio
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(VERSION_STUDIO_HASH)
        .to_string();

    let user_agent = req
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_USER_AGENT)
        .to_string();

    let timeout = Duration::from_secs(
        req.per_request_timeout_secs
            .unwrap_or(DEFAULT_PER_REQUEST_TIMEOUT_SECS)
            .max(1),
    );

    let mut logs = vec!["Testing connectivity...".to_string()];
    let mut join_set = JoinSet::new();

    for candidate in mirrors {
        let cli = client.clone();
        let exp = expected.clone();
        let ua = user_agent.clone();
        join_set.spawn(probe_single_mirror(
            cli,
            candidate.url,
            candidate.priority_ms,
            exp,
            ua,
            timeout,
        ));
    }

    let mut errors = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok(base_url)) => {
                join_set.abort_all();
                logs.push(format!("Got {base_url} as the optimal base URL"));
                return Ok(ProbeMirrorsResult { base_url, logs });
            }
            Ok(Err(err)) => {
                logs.push(format!("Mirror probe failed ({}): {}", err.code(), err));
                errors.push(err);
            }
            Err(join_err) => {
                if !join_err.is_cancelled() {
                    errors.push(DeploymentError::Network(join_err.to_string()));
                }
            }
        }
    }

    if let Some(non_timeout_idx) = errors
        .iter()
        .position(|e| !matches!(e, DeploymentError::Timeout(_)))
    {
        return Err(errors.swap_remove(non_timeout_idx));
    }

    Err(errors
        .into_iter()
        .next()
        .unwrap_or_else(|| DeploymentError::Timeout("All connection attempts timed out.".to_string())))
}
