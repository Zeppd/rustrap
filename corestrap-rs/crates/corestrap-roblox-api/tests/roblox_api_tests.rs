use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use corestrap_downloader::CancelToken;
use corestrap_roblox_api::{
    fetch_thumbnails_batch, fetch_universe_details, fetch_user_details, query_server_location,
    RobloxApiError, ServerLocationRequest, ThumbnailBatchRequest, ThumbnailRequestItem,
    UniverseDetailsRequest, UserDetailsRequest,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

enum MockResponse {
    Reply {
        status: u16,
        content_type: &'static str,
        body: Vec<u8>,
    },
    DropConnection,
}

async fn read_http_request(stream: &mut tokio::net::TcpStream) -> Option<(String, String, String)> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    let header_end;

    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 64 * 1024 {
            return None;
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = header_str.split("\r\n");
    let first_line = lines.next()?;
    let mut parts = first_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();

    let mut content_length: usize = 0;
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = val.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }

    let already_read = buf.len().saturating_sub(header_end);
    let mut remaining = content_length.saturating_sub(already_read);
    while remaining > 0 {
        let to_read = remaining.min(chunk.len());
        let n = stream.read(&mut chunk[..to_read]).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        remaining = remaining.saturating_sub(n);
    }

    let body_end = (header_end + content_length).min(buf.len());
    let body = String::from_utf8_lossy(&buf[header_end..body_end]).to_string();
    Some((method, path, body))
}

async fn start_mock_server<F>(handler: F) -> (String, JoinHandle<()>)
where
    F: Fn(&str, &str, &str) -> MockResponse + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);

    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                if let Some((method, path, body)) = read_http_request(&mut stream).await {
                    match h(&method, &path, &body) {
                        MockResponse::DropConnection => {
                            drop(stream);
                        }
                        MockResponse::Reply {
                            status,
                            content_type,
                            body: resp_body,
                        } => {
                            let reason = match status {
                                200 => "OK",
                                404 => "Not Found",
                                429 => "Too Many Requests",
                                _ => "Error",
                            };
                            let header = format!(
                                "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                resp_body.len()
                            );
                            let _ = stream.write_all(header.as_bytes()).await;
                            let _ = stream.write_all(&resp_body).await;
                            let _ = stream.flush().await;
                        }
                    }
                }
            });
        }
    });

    (format!("http://{addr}"), task)
}

#[tokio::test]
async fn thumbnails_batch_retries_pending_and_reorders_by_request_id() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let captured_body = Arc::new(Mutex::new(String::new()));
    let attempts_clone = Arc::clone(&attempts);
    let captured_clone = Arc::clone(&captured_body);

    let (base_url, handle) = start_mock_server(move |method, path, body| {
        assert_eq!(method, "POST");
        assert_eq!(path, "/v1/batch");
        *captured_clone.lock().unwrap() = body.to_string();

        let n = attempts_clone.fetch_add(1, Ordering::SeqCst);
        let resp = if n == 0 {
            json!({
                "data": [
                    { "requestId": "0", "targetId": 101, "state": "Pending", "imageUrl": null },
                    { "requestId": "1", "targetId": 202, "state": "Completed", "imageUrl": "https://cdn.example/202.png" }
                ]
            })
        } else {
            json!({
                "data": [
                    { "requestId": "1", "targetId": 202, "state": "Completed", "imageUrl": "https://cdn.example/202.png" },
                    { "requestId": "0", "targetId": 101, "state": "Completed", "imageUrl": "https://cdn.example/101.png" }
                ]
            })
        };

        MockResponse::Reply {
            status: 200,
            content_type: "application/json",
            body: serde_json::to_vec(&resp).unwrap(),
        }
    })
    .await;

    let client = reqwest::Client::new();
    let res = fetch_thumbnails_batch(
        &client,
        &ThumbnailBatchRequest {
            requests: vec![
                ThumbnailRequestItem {
                    target_id: 101,
                    thumb_type: "Asset".to_string(),
                    size: "512x512".to_string(),
                    format: "Png".to_string(),
                    is_circular: false,
                },
                ThumbnailRequestItem {
                    target_id: 202,
                    thumb_type: "Asset".to_string(),
                    size: "512x512".to_string(),
                    format: "Png".to_string(),
                    is_circular: false,
                },
            ],
            batch_url: Some(format!("{base_url}/v1/batch")),
            pending_retries: Some(3),
            retry_delay_ms: Some(10),
            http_retries: Some(2),
            user_agent: Some("Rustrap-Test".to_string()),
            timeout_secs: Some(5),
        },
        None,
    )
    .await
    .unwrap();

    handle.abort();

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(
        res.urls,
        vec![
            Some("https://cdn.example/101.png".to_string()),
            Some("https://cdn.example/202.png".to_string()),
        ]
    );
    assert!(res.logs.is_empty());

    let parsed: serde_json::Value =
        serde_json::from_str(&captured_body.lock().unwrap()).unwrap();
    assert_eq!(parsed[0]["requestId"], "0");
    assert_eq!(parsed[0]["targetId"], 101);
    assert_eq!(parsed[0]["type"], "Asset");
    assert_eq!(parsed[0]["size"], "512x512");
    assert_eq!(parsed[0]["format"], "Png");
    assert_eq!(parsed[0]["isCircular"], false);
    assert_eq!(parsed[1]["requestId"], "1");
}

#[tokio::test]
async fn thumbnails_batch_logs_ran_out_of_retries_and_error_states() {
    let (base_url, handle) = start_mock_server(|_, _, _| {
        let resp = json!({
            "data": [
                { "requestId": "0", "targetId": 1, "state": "Pending", "imageUrl": null },
                { "requestId": "1", "targetId": 2, "state": "Error", "errorCode": 4, "errorMessage": "Invalid target", "imageUrl": null },
                { "requestId": "2", "targetId": 3, "state": "Blocked", "imageUrl": null }
            ]
        });
        MockResponse::Reply {
            status: 200,
            content_type: "application/json",
            body: serde_json::to_vec(&resp).unwrap(),
        }
    })
    .await;

    let client = reqwest::Client::new();
    let res = fetch_thumbnails_batch(
        &client,
        &ThumbnailBatchRequest {
            requests: vec![
                ThumbnailRequestItem {
                    target_id: 1,
                    thumb_type: "Asset".to_string(),
                    size: "512x512".to_string(),
                    format: "Png".to_string(),
                    is_circular: false,
                },
                ThumbnailRequestItem {
                    target_id: 2,
                    thumb_type: "Asset".to_string(),
                    size: "512x512".to_string(),
                    format: "Png".to_string(),
                    is_circular: false,
                },
                ThumbnailRequestItem {
                    target_id: 3,
                    thumb_type: "Asset".to_string(),
                    size: "512x512".to_string(),
                    format: "Png".to_string(),
                    is_circular: false,
                },
            ],
            batch_url: Some(format!("{base_url}/v1/batch")),
            pending_retries: Some(2),
            retry_delay_ms: Some(5),
            http_retries: Some(1),
            user_agent: None,
            timeout_secs: Some(5),
        },
        None,
    )
    .await
    .unwrap();

    handle.abort();

    assert_eq!(res.urls, vec![None, None, None]);
    assert!(res.logs.iter().any(|l| l == "Ran out of retries"));
    assert!(res.logs.iter().any(|l| l == "1 is still pending"));
    assert!(res
        .logs
        .iter()
        .any(|l| l == "2 got error code 4 (Invalid target)"));
    assert!(res.logs.iter().any(|l| l == "3 got \"Blocked\""));
}

#[tokio::test]
async fn thumbnails_batch_retries_transient_transport_error() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_clone = Arc::clone(&attempts);

    let (base_url, handle) = start_mock_server(move |_, _, _| {
        let n = attempts_clone.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            MockResponse::DropConnection
        } else {
            let resp = json!({
                "data": [
                    { "requestId": "0", "targetId": 77, "state": "Completed", "imageUrl": "https://cdn.example/77.png" }
                ]
            });
            MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: serde_json::to_vec(&resp).unwrap(),
            }
        }
    })
    .await;

    let client = reqwest::Client::new();
    let res = fetch_thumbnails_batch(
        &client,
        &ThumbnailBatchRequest {
            requests: vec![ThumbnailRequestItem {
                target_id: 77,
                thumb_type: "Asset".to_string(),
                size: "512x512".to_string(),
                format: "Png".to_string(),
                is_circular: false,
            }],
            batch_url: Some(format!("{base_url}/v1/batch")),
            pending_retries: Some(1),
            retry_delay_ms: Some(5),
            http_retries: Some(3),
            user_agent: None,
            timeout_secs: Some(5),
        },
        None,
    )
    .await
    .unwrap();

    handle.abort();

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(res.urls, vec![Some("https://cdn.example/77.png".to_string())]);
}

#[tokio::test]
async fn thumbnails_batch_respects_cancel_token() {
    let (base_url, handle) = start_mock_server(|_, _, _| {
        let resp = json!({
            "data": [
                { "requestId": "0", "targetId": 1, "state": "Pending", "imageUrl": null }
            ]
        });
        MockResponse::Reply {
            status: 200,
            content_type: "application/json",
            body: serde_json::to_vec(&resp).unwrap(),
        }
    })
    .await;

    let client = reqwest::Client::new();
    let token = CancelToken::new();
    let token_clone = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(60)).await;
        token_clone.cancel();
    });

    let err = fetch_thumbnails_batch(
        &client,
        &ThumbnailBatchRequest {
            requests: vec![ThumbnailRequestItem {
                target_id: 1,
                thumb_type: "Asset".to_string(),
                size: "512x512".to_string(),
                format: "Png".to_string(),
                is_circular: false,
            }],
            batch_url: Some(format!("{base_url}/v1/batch")),
            pending_retries: Some(5),
            retry_delay_ms: Some(500),
            http_retries: Some(1),
            user_agent: None,
            timeout_secs: Some(5),
        },
        Some(&token),
    )
    .await
    .unwrap_err();

    handle.abort();

    assert!(matches!(err, RobloxApiError::Cancelled));
    assert_eq!(err.code(), "cancelled");
}

#[tokio::test]
async fn universe_details_bulk_fetches_games_and_icons_with_null_safety() {
    let (base_url, handle) = start_mock_server(|_, path, _| {
        if path == "/v1/games?universeIds=10,20" {
            let resp = json!({
                "data": [
                    {
                        "id": 20,
                        "rootPlaceId": 200,
                        "name": "Game Two",
                        "description": null,
                        "sourceName": null,
                        "sourceDescription": null,
                        "creator": {
                            "id": 2,
                            "name": "Creator Two",
                            "type": "Group",
                            "isRNVAccount": false,
                            "hasVerifiedBadge": true
                        },
                        "price": 100,
                        "allowedGearGenres": null,
                        "allowedGearCategories": [],
                        "playing": 50,
                        "visits": 999,
                        "maxPlayers": 12,
                        "created": "2024-01-01T00:00:00Z",
                        "updated": "2025-01-01T00:00:00Z",
                        "universeAvatarType": "MorphToR15",
                        "genre": "All",
                        "favoritedCount": 42
                    },
                    {
                        "id": 10,
                        "rootPlaceId": 100,
                        "name": "Game One",
                        "description": "Desc",
                        "creator": {
                            "id": 1,
                            "name": "Creator One",
                            "type": "User",
                            "isRNVAccount": false,
                            "hasVerifiedBadge": false
                        },
                        "price": null,
                        "playing": 10,
                        "visits": 100,
                        "maxPlayers": 20,
                        "created": "2023-01-01T00:00:00Z",
                        "updated": "2024-01-01T00:00:00Z"
                    }
                ]
            });
            MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: serde_json::to_vec(&resp).unwrap(),
            }
        } else if path == "/v1/games/icons?universeIds=10,20&returnPolicy=PlaceHolder&size=128x128&format=Png&isCircular=false" {
            let resp = json!({
                "data": [
                    { "targetId": 10, "state": "Completed", "imageUrl": "https://cdn.example/icon10.png" },
                    { "targetId": 20, "state": "Completed", "imageUrl": "https://cdn.example/icon20.png" }
                ]
            });
            MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: serde_json::to_vec(&resp).unwrap(),
            }
        } else {
            MockResponse::Reply {
                status: 404,
                content_type: "text/plain",
                body: b"not found".to_vec(),
            }
        }
    })
    .await;

    let client = reqwest::Client::new();
    let entries = fetch_universe_details(
        &client,
        &UniverseDetailsRequest {
            universe_ids: vec![10, 20, 10],
            games_base_url: Some(base_url.clone()),
            thumbnails_base_url: Some(base_url),
            icon_size: None,
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();

    handle.abort();

    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].data.id, 10);
    assert_eq!(entries[0].data.name, "Game One");
    assert_eq!(entries[0].data.price, None);
    assert_eq!(
        entries[0].thumbnail.image_url.as_deref(),
        Some("https://cdn.example/icon10.png")
    );
    assert_eq!(entries[1].data.id, 20);
    assert_eq!(entries[1].data.description, "");
    assert_eq!(entries[1].data.price, Some(100));
    assert!(entries[1].data.creator.has_verified_badge);
    assert_eq!(
        entries[1].thumbnail.image_url.as_deref(),
        Some("https://cdn.example/icon20.png")
    );
}

#[tokio::test]
async fn universe_details_empty_games_and_empty_thumbnails_behavior() {
    let thumb_hits = Arc::new(AtomicUsize::new(0));
    let thumb_hits_clone = Arc::clone(&thumb_hits);

    let (base_url, handle) = start_mock_server(move |_, path, _| {
        if path == "/v1/games?universeIds=1" {
            return MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: br#"{"data":[]}"#.to_vec(),
            };
        }
        if path == "/v1/games?universeIds=2" {
            return MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: br#"{"data":[{"id":2,"name":"NoIcon"}]}"#.to_vec(),
            };
        }
        if path.starts_with("/v1/games/icons") {
            thumb_hits_clone.fetch_add(1, Ordering::SeqCst);
            return MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: br#"{"data":[]}"#.to_vec(),
            };
        }
        MockResponse::Reply {
            status: 404,
            content_type: "text/plain",
            body: b"not found".to_vec(),
        }
    })
    .await;

    let client = reqwest::Client::new();
    let empty_entries = fetch_universe_details(
        &client,
        &UniverseDetailsRequest {
            universe_ids: vec![1],
            games_base_url: Some(base_url.clone()),
            thumbnails_base_url: Some(base_url.clone()),
            icon_size: None,
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert!(empty_entries.is_empty());
    assert_eq!(thumb_hits.load(Ordering::SeqCst), 0);

    let err = fetch_universe_details(
        &client,
        &UniverseDetailsRequest {
            universe_ids: vec![2],
            games_base_url: Some(base_url.clone()),
            thumbnails_base_url: Some(base_url),
            icon_size: None,
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap_err();

    handle.abort();

    assert!(matches!(err, RobloxApiError::InvalidHttpResponse(_)));
    assert_eq!(err.code(), "invalid_http_response");
    assert_eq!(thumb_hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn user_details_fetches_profile_and_avatar_headshot_and_handles_empty_thumb() {
    let (base_url, handle) = start_mock_server(|_, path, _| {
        if path == "/v1/users/42" || path == "/v1/users/99" {
            let id = if path.ends_with("42") { 42 } else { 99 };
            let resp = json!({
                "id": id,
                "name": "zeppd",
                "displayName": "Zeppd",
                "description": null,
                "created": "2020-01-01T00:00:00Z",
                "isBanned": false,
                "externalAppDisplayName": null,
                "hasVerifiedBadge": true
            });
            MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: serde_json::to_vec(&resp).unwrap(),
            }
        } else if path == "/v1/users/avatar-headshot?userIds=42&size=180x180&format=Png&isCircular=false" {
            let resp = json!({
                "data": [
                    { "targetId": 42, "state": "Completed", "imageUrl": "https://cdn.example/u42.png" }
                ]
            });
            MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: serde_json::to_vec(&resp).unwrap(),
            }
        } else if path == "/v1/users/avatar-headshot?userIds=99&size=180x180&format=Png&isCircular=false" {
            MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: br#"{"data":[]}"#.to_vec(),
            }
        } else {
            MockResponse::Reply {
                status: 404,
                content_type: "text/plain",
                body: b"not found".to_vec(),
            }
        }
    })
    .await;

    let client = reqwest::Client::new();
    let user = fetch_user_details(
        &client,
        &UserDetailsRequest {
            user_id: 42,
            users_base_url: Some(base_url.clone()),
            thumbnails_base_url: Some(base_url.clone()),
            avatar_size: None,
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();

    assert_eq!(user.data.id, 42);
    assert_eq!(user.data.display_name, "Zeppd");
    assert_eq!(user.data.description, "");
    assert!(user.data.has_verified_badge);
    assert_eq!(
        user.thumbnail.image_url.as_deref(),
        Some("https://cdn.example/u42.png")
    );

    let err = fetch_user_details(
        &client,
        &UserDetailsRequest {
            user_id: 99,
            users_base_url: Some(base_url.clone()),
            thumbnails_base_url: Some(base_url),
            avatar_size: None,
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap_err();

    handle.abort();

    assert_eq!(err.code(), "invalid_http_response");
}

#[tokio::test]
async fn server_location_formats_city_region_country_and_same_city_region() {
    let (base_url, handle) = start_mock_server(|_, path, _| {
        let resp = if path == "/128.116.1.1/json" {
            json!({ "city": "San Jose", "region": "California", "country": "US" })
        } else if path == "/128.116.2.2/json" {
            json!({ "city": "Singapore", "region": "Singapore", "country": "SG" })
        } else {
            return MockResponse::Reply {
                status: 404,
                content_type: "text/plain",
                body: b"not found".to_vec(),
            };
        };
        MockResponse::Reply {
            status: 200,
            content_type: "application/json",
            body: serde_json::to_vec(&resp).unwrap(),
        }
    })
    .await;

    let client = reqwest::Client::new();
    let sj = query_server_location(
        &client,
        &ServerLocationRequest {
            ip_address: "128.116.1.1".to_string(),
            base_url: Some(base_url.clone()),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert_eq!(sj.location, "San Jose, California, US");

    let sg = query_server_location(
        &client,
        &ServerLocationRequest {
            ip_address: "128.116.2.2".to_string(),
            base_url: Some(base_url),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert_eq!(sg.location, "Singapore, SG");

    handle.abort();
}

#[tokio::test]
async fn server_location_rejects_blank_city_invalid_ip_and_http_errors() {
    let (base_url, handle) = start_mock_server(|_, path, _| {
        if path == "/128.116.3.3/json" {
            MockResponse::Reply {
                status: 200,
                content_type: "application/json",
                body: br#"{"city":"","region":"Tokyo","country":"JP"}"#.to_vec(),
            }
        } else {
            MockResponse::Reply {
                status: 429,
                content_type: "text/plain",
                body: b"rate limited".to_vec(),
            }
        }
    })
    .await;

    let client = reqwest::Client::new();

    for bad_ip in ["", "10.0.0.1", "128.116.1.1/extra"] {
        let err = query_server_location(
            &client,
            &ServerLocationRequest {
                ip_address: bad_ip.to_string(),
                base_url: Some(base_url.clone()),
                user_agent: None,
                timeout_secs: Some(5),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code(), "invalid_request", "ip={bad_ip}");
    }

    let blank_err = query_server_location(
        &client,
        &ServerLocationRequest {
            ip_address: "128.116.3.3".to_string(),
            base_url: Some(base_url.clone()),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(blank_err.code(), "invalid_http_response");

    let rate_err = query_server_location(
        &client,
        &ServerLocationRequest {
            ip_address: "128.116.4.4".to_string(),
            base_url: Some(base_url),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(rate_err.code(), "http_status");

    handle.abort();
}
