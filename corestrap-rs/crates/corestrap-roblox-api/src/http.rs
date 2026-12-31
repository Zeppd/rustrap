use std::time::Duration;

use corestrap_downloader::CancelToken;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use crate::error::RobloxApiError;

pub(crate) const DEFAULT_USER_AGENT: &str = "Rustrap-RobloxApi";
pub(crate) const DEFAULT_TIMEOUT_SECS: u64 = 30;
const CANCEL_POLL_INTERVAL_MS: u64 = 50;

pub(crate) fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    let opt = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

pub(crate) fn deserialize_null_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    let opt = Option::<Vec<T>>::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

pub(crate) fn resolve_user_agent(ua: Option<&str>) -> &str {
    match ua.map(str::trim) {
        Some(value) if !value.is_empty() => value,
        _ => DEFAULT_USER_AGENT,
    }
}

pub(crate) fn resolve_timeout(timeout_secs: Option<u64>) -> Duration {
    Duration::from_secs(timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS).max(1))
}

pub(crate) fn trim_base_url<'a>(override_url: Option<&'a str>, default_url: &'a str) -> &'a str {
    let raw = match override_url.map(str::trim) {
        Some(value) if !value.is_empty() => value,
        _ => default_url,
    };
    raw.trim_end_matches('/')
}

pub(crate) async fn sleep_cancellable(
    duration: Duration,
    cancel: Option<&CancelToken>,
) -> Result<(), RobloxApiError> {
    let mut remaining = duration;
    let slice = Duration::from_millis(CANCEL_POLL_INTERVAL_MS);

    while !remaining.is_zero() {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(RobloxApiError::Cancelled);
        }
        let step = remaining.min(slice);
        tokio::time::sleep(step).await;
        remaining = remaining.saturating_sub(step);
    }

    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(RobloxApiError::Cancelled);
    }

    Ok(())
}

async fn read_json_response<T: DeserializeOwned>(
    response: reqwest::Response,
    url: &str,
    timeout: Duration,
) -> Result<T, RobloxApiError> {
    let status = response.status();
    if !status.is_success() {
        let message = status.canonical_reason().unwrap_or("HTTP Error").to_string();
        return Err(RobloxApiError::HttpStatus {
            status: status.as_u16(),
            message,
        });
    }

    let body = tokio::time::timeout(timeout, response.text())
        .await
        .map_err(|_| RobloxApiError::Timeout(format!("Timed out reading body from {url}")))?
        .map_err(|e| {
            if e.is_timeout() {
                RobloxApiError::Timeout(e.to_string())
            } else {
                RobloxApiError::Network(e.to_string())
            }
        })?;

    serde_json::from_str::<T>(&body).map_err(|e| RobloxApiError::InvalidJson(e.to_string()))
}

pub(crate) async fn get_json<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    timeout: Duration,
) -> Result<T, RobloxApiError> {
    let response = tokio::time::timeout(
        timeout,
        client
            .get(url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .send(),
    )
    .await
    .map_err(|_| RobloxApiError::Timeout(format!("Timed out connecting to {url}")))?
    .map_err(|e| {
        if e.is_timeout() {
            RobloxApiError::Timeout(e.to_string())
        } else {
            RobloxApiError::Network(e.to_string())
        }
    })?;

    read_json_response(response, url, timeout).await
}

pub(crate) async fn post_json_with_retries<Req: Serialize, Res: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    payload: &Req,
    user_agent: &str,
    timeout: Duration,
    retries: u32,
    cancel: Option<&CancelToken>,
) -> Result<Res, RobloxApiError> {
    let body = serde_json::to_string(payload)
        .map_err(|e| RobloxApiError::InvalidRequest(format!("Failed to serialize payload: {e}")))?;
    let max_attempts = retries.max(1);

    for attempt in 1..=max_attempts {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(RobloxApiError::Cancelled);
        }

        let send_res = tokio::time::timeout(
            timeout,
            client
                .post(url)
                .header(reqwest::header::USER_AGENT, user_agent)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.clone())
                .send(),
        )
        .await;

        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(RobloxApiError::Cancelled);
        }

        match send_res {
            Ok(Ok(response)) => {
                return read_json_response(response, url, timeout).await;
            }
            Ok(Err(e)) => {
                if attempt == max_attempts {
                    return if e.is_timeout() {
                        Err(RobloxApiError::Timeout(e.to_string()))
                    } else {
                        Err(RobloxApiError::Network(e.to_string()))
                    };
                }
            }
            Err(_) => {
                if attempt == max_attempts {
                    return Err(RobloxApiError::Timeout(format!(
                        "Timed out connecting to {url}"
                    )));
                }
            }
        }
    }

    Err(RobloxApiError::Network(format!(
        "Failed to POST to {url} after {max_attempts} attempts"
    )))
}
