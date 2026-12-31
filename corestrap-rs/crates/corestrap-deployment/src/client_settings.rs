use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};

use crate::error::DeploymentError;
use crate::mirrors::DEFAULT_CHANNEL;

pub const PRIMARY_CLIENT_SETTINGS: &str = "https://clientsettingscdn.roblox.com";
pub const FALLBACK_CLIENT_SETTINGS: &str = "https://clientsettings.roblox.com";
const DEFAULT_USER_AGENT: &str = "Rustrap-Deployment";
const DEFAULT_TIMEOUT_SECS: u64 = 30;
const BAD_CHANNEL_CODES: &[u16] = &[401, 403, 404];

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    let opt = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientVersionRequest {
    pub binary_type: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub primary_base_url: Option<String>,
    #[serde(default)]
    pub fallback_base_url: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawClientVersion {
    version: String,
    #[serde(rename = "clientVersionUpload")]
    client_version_upload: String,
    #[serde(
        rename = "bootstrapperVersion",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    bootstrapper_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientVersionResult {
    pub version: String,
    pub client_version_upload: String,
    pub bootstrapper_version: String,
    pub used_fallback: bool,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationSettingsRequest {
    pub application_name: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub primary_base_url: Option<String>,
    #[serde(default)]
    pub fallback_base_url: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationSettingsResult {
    pub application_settings: HashMap<String, String>,
    pub used_fallback: bool,
    pub logs: Vec<String>,
}

async fn get_text(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    timeout: Duration,
    bad_channel_check: bool,
) -> Result<String, DeploymentError> {
    let response = tokio::time::timeout(
        timeout,
        client
            .get(url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .send(),
    )
    .await
    .map_err(|_| DeploymentError::Timeout(format!("Timed out connecting to {url}")))?
    .map_err(|e| {
        if e.is_timeout() {
            DeploymentError::Timeout(e.to_string())
        } else {
            DeploymentError::Network(e.to_string())
        }
    })?;

    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        if bad_channel_check && BAD_CHANNEL_CODES.contains(&status) {
            return Err(DeploymentError::InvalidChannel {
                status,
                message: format!("Channel endpoint returned HTTP {status}"),
            });
        }
        return Err(DeploymentError::HttpStatus {
            status,
            message: format!("Endpoint returned HTTP {status} ({url})"),
        });
    }

    tokio::time::timeout(timeout, response.text())
        .await
        .map_err(|_| DeploymentError::Timeout(format!("Timed out reading response from {url}")))?
        .map_err(|e| DeploymentError::Network(e.to_string()))
}

fn parse_client_version(raw_json: &str) -> Result<RawClientVersion, DeploymentError> {
    serde_json::from_str::<RawClientVersion>(raw_json)
        .map_err(|e| DeploymentError::InvalidJson(e.to_string()))
}

pub async fn fetch_client_version(
    client: &reqwest::Client,
    req: &ClientVersionRequest,
) -> Result<ClientVersionResult, DeploymentError> {
    let channel = if req.channel.trim().is_empty() {
        DEFAULT_CHANNEL
    } else {
        req.channel.trim()
    };
    let is_default = channel.eq_ignore_ascii_case(DEFAULT_CHANNEL);

    let path = if is_default {
        format!("/v2/client-version/{}", req.binary_type.trim())
    } else {
        format!("/v2/client-version/{}/channel/{channel}", req.binary_type.trim())
    };

    let primary = req
        .primary_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(PRIMARY_CLIENT_SETTINGS)
        .trim_end_matches('/');

    let fallback = req
        .fallback_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(FALLBACK_CLIENT_SETTINGS)
        .trim_end_matches('/');

    let user_agent = req
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);

    let timeout = Duration::from_secs(req.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS).max(1));
    let mut logs = Vec::new();

    let primary_url = format!("{primary}{path}");
    match get_text(client, &primary_url, user_agent, timeout, !is_default).await {
        Ok(raw) => {
            let parsed = parse_client_version(&raw)?;
            Ok(ClientVersionResult {
                version: parsed.version,
                client_version_upload: parsed.client_version_upload,
                bootstrapper_version: parsed.bootstrapper_version,
                used_fallback: false,
                logs,
            })
        }
        Err(err @ DeploymentError::InvalidChannel { .. }) => Err(err),
        Err(err) => {
            logs.push("Failed to contact clientsettingscdn! Falling back to clientsettings...".to_string());
            logs.push(format!("Primary error ({}): {err}", err.code()));

            let fallback_url = format!("{fallback}{path}");
            let raw = get_text(client, &fallback_url, user_agent, timeout, !is_default).await?;
            let parsed = parse_client_version(&raw)?;
            Ok(ClientVersionResult {
                version: parsed.version,
                client_version_upload: parsed.client_version_upload,
                bootstrapper_version: parsed.bootstrapper_version,
                used_fallback: true,
                logs,
            })
        }
    }
}

fn parse_application_settings(raw_json: &str) -> Result<HashMap<String, String>, DeploymentError> {
    let root: serde_json::Value =
        serde_json::from_str(raw_json).map_err(|e| DeploymentError::InvalidJson(e.to_string()))?;

    let settings_val = root
        .get("applicationSettings")
        .ok_or_else(|| DeploymentError::InvalidJson("Missing 'applicationSettings' field".to_string()))?;

    let obj = settings_val.as_object().ok_or_else(|| {
        DeploymentError::InvalidJson("Deserialised application settings is null!".to_string())
    })?;

    let mut out = HashMap::with_capacity(obj.len());
    for (k, v) in obj {
        let converted = match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Bool(b) => b.to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Null => continue,
            other => other.to_string(),
        };
        out.insert(k.clone(), converted);
    }

    Ok(out)
}

pub async fn fetch_application_settings(
    client: &reqwest::Client,
    req: &ApplicationSettingsRequest,
) -> Result<ApplicationSettingsResult, DeploymentError> {
    let channel_lower = req.channel.trim().to_ascii_lowercase();
    let mut path = format!("/v2/settings/application/{}", req.application_name.trim());
    if !channel_lower.is_empty() && channel_lower != DEFAULT_CHANNEL {
        path.push_str(&format!("/bucket/{channel_lower}"));
    }

    let primary = req
        .primary_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(PRIMARY_CLIENT_SETTINGS)
        .trim_end_matches('/');

    let fallback = req
        .fallback_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(FALLBACK_CLIENT_SETTINGS)
        .trim_end_matches('/');

    let user_agent = req
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);

    let timeout = Duration::from_secs(req.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS).max(1));
    let mut logs = vec!["Fetching fast flags".to_string()];

    let primary_url = format!("{primary}{path}");
    match get_text(client, &primary_url, user_agent, timeout, false).await {
        Ok(raw) => Ok(ApplicationSettingsResult {
            application_settings: parse_application_settings(&raw)?,
            used_fallback: false,
            logs,
        }),
        Err(err) => {
            logs.push("Failed to contact clientsettingscdn! Falling back to clientsettings...".to_string());
            logs.push(format!("Primary error ({}): {err}", err.code()));

            let fallback_url = format!("{fallback}{path}");
            let raw = get_text(client, &fallback_url, user_agent, timeout, false).await?;
            Ok(ApplicationSettingsResult {
                application_settings: parse_application_settings(&raw)?,
                used_fallback: true,
                logs,
            })
        }
    }
}
