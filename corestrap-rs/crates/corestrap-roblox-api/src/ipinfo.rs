use serde::{Deserialize, Serialize};

use crate::error::RobloxApiError;
use crate::http::{
    deserialize_null_default, get_json, resolve_timeout, resolve_user_agent, trim_base_url,
};

pub const DEFAULT_IPINFO_BASE_URL: &str = "https://ipinfo.io";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerLocationRequest {
    pub ip_address: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerLocationResult {
    pub location: String,
    pub city: String,
    pub region: String,
    pub country: String,
}

#[derive(Debug, Deserialize)]
struct RawIpInfo {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    city: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    region: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    country: String,
}

pub fn is_valid_machine_address(ip: &str) -> bool {
    let trimmed = ip.trim();
    !trimmed.is_empty()
        && !trimmed.starts_with("10.")
        && !trimmed
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '\\'))
}

pub fn format_location(city: &str, region: &str, country: &str) -> Result<String, RobloxApiError> {
    let city = city.trim();
    let region = region.trim();
    let country = country.trim();

    if city.is_empty() {
        return Err(RobloxApiError::InvalidHttpResponse(
            "Reported city was blank".to_string(),
        ));
    }

    if city == region {
        Ok(format!("{region}, {country}"))
    } else {
        Ok(format!("{city}, {region}, {country}"))
    }
}

pub async fn query_server_location(
    client: &reqwest::Client,
    req: &ServerLocationRequest,
) -> Result<ServerLocationResult, RobloxApiError> {
    if !is_valid_machine_address(&req.ip_address) {
        return Err(RobloxApiError::InvalidRequest(format!(
            "Machine address is invalid ({})",
            req.ip_address
        )));
    }

    let ip = req.ip_address.trim();
    let base_url = trim_base_url(req.base_url.as_deref(), DEFAULT_IPINFO_BASE_URL);
    let user_agent = resolve_user_agent(req.user_agent.as_deref());
    let timeout = resolve_timeout(req.timeout_secs);
    let url = format!("{base_url}/{ip}/json");

    let raw: RawIpInfo = get_json(client, &url, user_agent, timeout).await?;
    let location = format_location(&raw.city, &raw.region, &raw.country)?;

    Ok(ServerLocationResult {
        location,
        city: raw.city.trim().to_string(),
        region: raw.region.trim().to_string(),
        country: raw.country.trim().to_string(),
    })
}
