use std::time::Duration;

use corestrap_downloader::CancelToken;
use serde::{Deserialize, Serialize};

use crate::error::RobloxApiError;
use crate::http::{
    deserialize_null_default, post_json_with_retries, resolve_timeout, resolve_user_agent,
    sleep_cancellable,
};

pub const DEFAULT_THUMBNAIL_BATCH_URL: &str = "https://thumbnails.roblox.com/v1/batch";
const DEFAULT_PENDING_RETRIES: u32 = 5;
const DEFAULT_RETRY_DELAY_MS: u64 = 500;
const DEFAULT_HTTP_RETRIES: u32 = 3;

fn default_thumb_type() -> String {
    "Avatar".to_string()
}

fn default_thumb_size() -> String {
    "30x30".to_string()
}

fn default_thumb_format() -> String {
    "Png".to_string()
}

fn default_is_circular() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailRequestItem {
    pub target_id: u64,
    #[serde(rename = "type", default = "default_thumb_type")]
    pub thumb_type: String,
    #[serde(default = "default_thumb_size")]
    pub size: String,
    #[serde(default = "default_thumb_format")]
    pub format: String,
    #[serde(default = "default_is_circular")]
    pub is_circular: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailBatchRequest {
    pub requests: Vec<ThumbnailRequestItem>,
    #[serde(default)]
    pub batch_url: Option<String>,
    #[serde(default)]
    pub pending_retries: Option<u32>,
    #[serde(default)]
    pub retry_delay_ms: Option<u64>,
    #[serde(default)]
    pub http_retries: Option<u32>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailInfo {
    pub request_id: Option<String>,
    pub error_code: i32,
    pub error_message: Option<String>,
    pub target_id: i64,
    pub state: String,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailBatchResult {
    pub urls: Vec<Option<String>>,
    pub items: Vec<ThumbnailInfo>,
    pub logs: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RawThumbnailRequest {
    request_id: String,
    target_id: u64,
    #[serde(rename = "type")]
    thumb_type: String,
    size: String,
    format: String,
    is_circular: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawThumbnailResponse {
    #[serde(default)]
    request_id: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    error_code: i32,
    #[serde(default)]
    error_message: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    target_id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    state: String,
    #[serde(default)]
    image_url: Option<String>,
}

impl RawThumbnailResponse {
    pub(crate) fn into_info(self) -> ThumbnailInfo {
        ThumbnailInfo {
            request_id: self.request_id,
            error_code: self.error_code,
            error_message: self.error_message,
            target_id: self.target_id,
            state: self.state,
            image_url: self.image_url,
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawThumbnailBatchResponse {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    data: Vec<RawThumbnailResponse>,
}

pub async fn fetch_thumbnails_batch(
    client: &reqwest::Client,
    req: &ThumbnailBatchRequest,
    cancel: Option<&CancelToken>,
) -> Result<ThumbnailBatchResult, RobloxApiError> {
    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(RobloxApiError::Cancelled);
    }

    if req.requests.is_empty() {
        return Ok(ThumbnailBatchResult {
            urls: Vec::new(),
            items: Vec::new(),
            logs: Vec::new(),
        });
    }

    let url = match req.batch_url.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => value,
        _ => DEFAULT_THUMBNAIL_BATCH_URL,
    };
    let pending_retries = req.pending_retries.unwrap_or(DEFAULT_PENDING_RETRIES).max(1);
    let retry_delay_ms = req.retry_delay_ms.unwrap_or(DEFAULT_RETRY_DELAY_MS);
    let http_retries = req.http_retries.unwrap_or(DEFAULT_HTTP_RETRIES).max(1);
    let user_agent = resolve_user_agent(req.user_agent.as_deref());
    let timeout = resolve_timeout(req.timeout_secs);

    let payload: Vec<RawThumbnailRequest> = req
        .requests
        .iter()
        .enumerate()
        .map(|(i, item)| RawThumbnailRequest {
            request_id: i.to_string(),
            target_id: item.target_id,
            thumb_type: item.thumb_type.clone(),
            size: item.size.clone(),
            format: item.format.clone(),
            is_circular: item.is_circular,
        })
        .collect();

    let mut logs = Vec::new();
    let mut last_items = Vec::new();

    for attempt in 1..=pending_retries {
        let resp: RawThumbnailBatchResponse = post_json_with_retries(
            client,
            url,
            &payload,
            user_agent,
            timeout,
            http_retries,
            cancel,
        )
        .await?;

        if resp.data.is_empty() {
            return Err(RobloxApiError::InvalidHttpResponse(
                "Deserialised ThumbnailBatchResponse data is empty".to_string(),
            ));
        }

        last_items = resp.data.into_iter().map(RawThumbnailResponse::into_info).collect();

        if last_items.iter().all(|item| item.state != "Pending") {
            break;
        }

        if attempt == pending_retries {
            logs.push("Ran out of retries".to_string());
        } else {
            sleep_cancellable(Duration::from_millis(retry_delay_ms * u64::from(attempt)), cancel)
                .await?;
        }
    }

    let mut urls = vec![None; req.requests.len()];
    for item in &last_items {
        if item.state == "Pending" {
            logs.push(format!("{} is still pending", item.target_id));
        } else if item.state == "Error" {
            logs.push(format!(
                "{} got error code {} ({})",
                item.target_id,
                item.error_code,
                item.error_message.as_deref().unwrap_or("")
            ));
        } else if item.state != "Completed" {
            logs.push(format!("{} got \"{}\"", item.target_id, item.state));
        }

        if let Some(idx) = item
            .request_id
            .as_deref()
            .and_then(|id| id.parse::<usize>().ok())
        {
            if idx < urls.len() {
                urls[idx] = item.image_url.clone();
            }
        }
    }

    Ok(ThumbnailBatchResult {
        urls,
        items: last_items,
        logs,
    })
}
