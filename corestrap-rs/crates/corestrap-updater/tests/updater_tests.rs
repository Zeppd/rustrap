use std::sync::Arc;
use std::time::Duration;

use corestrap_downloader::CancelToken;
use corestrap_updater::{
    check_for_update, compare_versions, download_update, parse_expected_sha256, sha256_bytes,
    CheckUpdateRequest, DownloadUpdateRequest, UpdaterError,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_mock_server<F>(handler: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(String) -> (u16, &'static str, Vec<u8>, Option<Duration>, bool) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let handler = Arc::new(handler);

    let join = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let Ok(n) = socket.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let path = req_str
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();

                let (status, content_type, body, chunk_delay, truncate) = h(path);
                let declared_len = if truncate {
                    body.len() + 64
                } else {
                    body.len()
                };
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    500 => "Internal Server Error",
                    _ => "Status",
                };
                let header = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {declared_len}\r\nConnection: close\r\n\r\n"
                );
                if socket.write_all(header.as_bytes()).await.is_err() {
                    return;
                }

                if let Some(delay) = chunk_delay {
                    for chunk in body.chunks(8) {
                        if socket.write_all(chunk).await.is_err() {
                            return;
                        }
                        let _ = socket.flush().await;
                        tokio::time::sleep(delay).await;
                    }
                } else {
                    let _ = socket.write_all(&body).await;
                }
                let _ = socket.shutdown().await;
            });
        }
    });

    (base_url, join)
}

#[test]
fn version_comparison_handles_prefixes_metadata_and_errors() {
    assert_eq!(compare_versions("2.14.0", "v2.14.1").unwrap(), -1);
    assert_eq!(compare_versions("v2.14.1", "2.14.1").unwrap(), 0);
    assert_eq!(compare_versions("2.14.1+abc123", "2.14.0").unwrap(), 1);
    assert_eq!(compare_versions("2.14", "2.14.0.0").unwrap(), 0);
    assert_eq!(compare_versions("V2.14.0.1", "2.14.0").unwrap(), 1);
    assert!(matches!(
        compare_versions("2", "2.14.0"),
        Err(UpdaterError::InvalidVersion(_))
    ));
    assert!(matches!(
        compare_versions("2.14.beta", "2.14.0"),
        Err(UpdaterError::InvalidVersion(_))
    ));
}

#[test]
fn parse_sha256_handles_formats_comments_and_invalid_entries() {
    let valid_hash = "C5BD3D00962D4EC303811B8D8F7B23DE2F0DCE7A6B008AF2AC6E366A475BCE1E";
    let content = format!(
        "# Release checksums\r\n\
         deadbeef  Rustrap-v2.14.1.exe\r\n\
         {valid_hash} *release/Rustrap-v2.14.1.exe\n\
         0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  other.exe\n"
    );

    assert_eq!(
        parse_expected_sha256(&content, "Rustrap-v2.14.1.exe"),
        Some(valid_hash.to_ascii_lowercase())
    );
    assert_eq!(
        parse_expected_sha256(&content, "rustrap-v2.14.1.exe"),
        Some(valid_hash.to_ascii_lowercase())
    );
    assert_eq!(parse_expected_sha256(&content, "missing.exe"), None);
    assert_eq!(parse_expected_sha256("", "Rustrap-v2.14.1.exe"), None);
}

#[tokio::test]
async fn check_update_selects_exe_even_when_checksums_is_first_asset() {
    let (base_url, handle) = spawn_mock_server(move |path| {
        assert_eq!(path, "/repos/Zeppd/rustrap/releases/latest");
        let body = serde_json::json!({
            "tag_name": "v2.15.0",
            "name": null,
            "body": null,
            "created_at": "2026-12-26T00:00:00Z",
            "assets": [
                { "name": "SHA256SUMS.txt", "browser_download_url": "https://example.invalid/SHA256SUMS.txt", "size": 86 },
                { "name": "Rustrap-v2.15.0.exe", "browser_download_url": "https://example.invalid/Rustrap-v2.15.0.exe", "size": 12345 }
            ]
        })
        .to_string()
        .into_bytes();
        (200, "application/json", body, None, false)
    })
    .await;

    let client = reqwest::Client::new();
    let res = check_for_update(
        &client,
        &CheckUpdateRequest {
            current_version: "2.14.1".to_string(),
            repository: None,
            api_url: Some(format!("{base_url}/repos/Zeppd/rustrap/releases/latest")),
            user_agent: Some("Rustrap-Test".to_string()),
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();

    assert!(res.update_available);
    assert_eq!(res.comparison, -1);
    assert_eq!(
        res.selected_asset.as_ref().unwrap().name,
        "Rustrap-v2.15.0.exe"
    );
    assert_eq!(
        res.checksum_asset.as_ref().unwrap().name,
        "SHA256SUMS.txt"
    );
    handle.abort();
}

#[tokio::test]
async fn check_update_reports_up_to_date_and_newer_current() {
    let (base_url, handle) = spawn_mock_server(move |_| {
        let body = serde_json::json!({
            "tag_name": "v2.14.1",
            "name": "Rustrap v2.14.1",
            "assets": []
        })
        .to_string()
        .into_bytes();
        (200, "application/json", body, None, false)
    })
    .await;

    let client = reqwest::Client::new();
    let eq_res = check_for_update(
        &client,
        &CheckUpdateRequest {
            current_version: "2.14.1".to_string(),
            repository: None,
            api_url: Some(base_url.clone()),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert!(!eq_res.update_available);
    assert_eq!(eq_res.comparison, 0);

    let gt_res = check_for_update(
        &client,
        &CheckUpdateRequest {
            current_version: "2.14.2".to_string(),
            repository: None,
            api_url: Some(base_url),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert!(!gt_res.update_available);
    assert_eq!(gt_res.comparison, 1);

    handle.abort();
}

#[tokio::test]
async fn download_update_streams_verifies_sha256_and_reuses_cache() {
    let payload = b"rustrap-update-binary-payload-v2.15.0".to_vec();
    let expected_hash = sha256_bytes(&payload);
    let checksums = format!("{expected_hash}  Rustrap-v2.15.0.exe\n").into_bytes();
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hits_srv = Arc::clone(&hits);

    let (base_url, handle) = spawn_mock_server(move |path| {
        if path == "/SHA256SUMS.txt" {
            (200, "text/plain", checksums.clone(), None, false)
        } else {
            hits_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            (
                200,
                "application/octet-stream",
                payload.clone(),
                None,
                false,
            )
        }
    })
    .await;

    let tmp = tempfile::tempdir().unwrap();
    let client = reqwest::Client::new();
    let req = DownloadUpdateRequest {
        tag_name: "v2.15.0".to_string(),
        asset_name: "Rustrap-v2.15.0.exe".to_string(),
        download_url: format!("{base_url}/Rustrap-v2.15.0.exe"),
        expected_size: 37,
        checksum_url: Some(format!("{base_url}/SHA256SUMS.txt")),
        dest_dir: tmp.path().to_string_lossy().into_owned(),
        user_agent: Some("Rustrap-Test".to_string()),
        header_timeout_secs: Some(5),
        stall_timeout_secs: Some(5),
        overall_timeout_secs: Some(15),
    };

    let mut progress_events = Vec::new();
    let first = download_update(
        &client,
        &req,
        None,
        Some(|dl, tot| progress_events.push((dl, tot))),
    )
    .await
    .unwrap();
    assert_eq!(first.status, "downloaded");
    assert!(first.sha256_verified);
    assert_eq!(first.sha256.as_deref(), Some(expected_hash.as_str()));
    assert!(!progress_events.is_empty());
    assert_eq!(progress_events.last().unwrap().0, 37);
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

    let second = download_update::<fn(u64, u64)>(&client, &req, None, None)
        .await
        .unwrap();
    assert_eq!(second.status, "cached");
    assert!(second.sha256_verified);
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

    handle.abort();
}

#[tokio::test]
async fn download_update_redownloads_same_size_corrupted_cache() {
    let payload = b"good-binary-content!".to_vec();
    let corrupted = b"BAD!-binary-content!".to_vec();
    assert_eq!(payload.len(), corrupted.len());
    let expected_size = payload.len() as u64;
    let expected_hash = sha256_bytes(&payload);
    let checksums = format!("{expected_hash}  Rustrap-v2.15.0.exe\n").into_bytes();

    let (base_url, handle) = spawn_mock_server(move |path| {
        if path == "/SHA256SUMS.txt" {
            (200, "text/plain", checksums.clone(), None, false)
        } else {
            (200, "application/octet-stream", payload.clone(), None, false)
        }
    })
    .await;

    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("Rustrap-v2.15.0.exe");
    tokio::fs::write(&target, &corrupted).await.unwrap();

    let client = reqwest::Client::new();
    let req = DownloadUpdateRequest {
        tag_name: "v2.15.0".to_string(),
        asset_name: "Rustrap-v2.15.0.exe".to_string(),
        download_url: format!("{base_url}/Rustrap-v2.15.0.exe"),
        expected_size,
        checksum_url: Some(format!("{base_url}/SHA256SUMS.txt")),
        dest_dir: tmp.path().to_string_lossy().into_owned(),
        user_agent: None,
        header_timeout_secs: Some(5),
        stall_timeout_secs: Some(5),
        overall_timeout_secs: Some(15),
    };

    let res = download_update::<fn(u64, u64)>(&client, &req, None, None)
        .await
        .unwrap();
    assert_eq!(res.status, "downloaded");
    assert!(res.sha256_verified);
    assert_eq!(tokio::fs::read(&target).await.unwrap(), b"good-binary-content!");

    handle.abort();
}

#[tokio::test]
async fn download_update_rejects_sha256_mismatch_and_cleans_part() {
    let payload = b"tampered-update-payload".to_vec();
    let wrong_hash = "0".repeat(64);
    let checksums = format!("{wrong_hash}  Rustrap-v2.15.0.exe\n").into_bytes();

    let (base_url, handle) = spawn_mock_server(move |path| {
        if path == "/SHA256SUMS.txt" {
            (200, "text/plain", checksums.clone(), None, false)
        } else {
            (200, "application/octet-stream", payload.clone(), None, false)
        }
    })
    .await;

    let tmp = tempfile::tempdir().unwrap();
    let client = reqwest::Client::new();
    let req = DownloadUpdateRequest {
        tag_name: "v2.15.0".to_string(),
        asset_name: "Rustrap-v2.15.0.exe".to_string(),
        download_url: format!("{base_url}/Rustrap-v2.15.0.exe"),
        expected_size: 0,
        checksum_url: Some(format!("{base_url}/SHA256SUMS.txt")),
        dest_dir: tmp.path().to_string_lossy().into_owned(),
        user_agent: None,
        header_timeout_secs: Some(5),
        stall_timeout_secs: Some(5),
        overall_timeout_secs: Some(15),
    };

    let err = download_update::<fn(u64, u64)>(&client, &req, None, None)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "checksum_mismatch");
    assert!(!tmp.path().join("Rustrap-v2.15.0.exe").exists());
    assert!(!tmp.path().join("Rustrap-v2.15.0.exe.part").exists());

    handle.abort();
}

#[tokio::test]
async fn download_update_skips_sha256_when_checksum_url_missing() {
    let payload = b"legacy-release-without-checksum".to_vec();
    let expected_len = payload.len() as u64;

    let (base_url, handle) = spawn_mock_server(move |_| {
        (200, "application/octet-stream", payload.clone(), None, false)
    })
    .await;

    let tmp = tempfile::tempdir().unwrap();
    let client = reqwest::Client::new();
    let req = DownloadUpdateRequest {
        tag_name: "v2.13.0".to_string(),
        asset_name: "Rustrap-v2.13.0.exe".to_string(),
        download_url: format!("{base_url}/Rustrap-v2.13.0.exe"),
        expected_size: expected_len,
        checksum_url: None,
        dest_dir: tmp.path().to_string_lossy().into_owned(),
        user_agent: None,
        header_timeout_secs: Some(5),
        stall_timeout_secs: Some(5),
        overall_timeout_secs: Some(15),
    };

    let res = download_update::<fn(u64, u64)>(&client, &req, None, None)
        .await
        .unwrap();
    assert_eq!(res.status, "downloaded");
    assert!(!res.sha256_verified);
    assert!(tmp.path().join("Rustrap-v2.13.0.exe").exists());

    handle.abort();
}

#[tokio::test]
async fn download_update_handles_truncated_stream_and_cancellation() {
    let payload = vec![b'A'; 128];

    let (trunc_url, trunc_handle) = spawn_mock_server(move |_| {
        (200, "application/octet-stream", payload.clone(), None, true)
    })
    .await;

    let tmp = tempfile::tempdir().unwrap();
    let client = reqwest::Client::new();
    let trunc_req = DownloadUpdateRequest {
        tag_name: "v2.15.0".to_string(),
        asset_name: "trunc.exe".to_string(),
        download_url: format!("{trunc_url}/trunc.exe"),
        expected_size: 0,
        checksum_url: None,
        dest_dir: tmp.path().to_string_lossy().into_owned(),
        user_agent: None,
        header_timeout_secs: Some(5),
        stall_timeout_secs: Some(5),
        overall_timeout_secs: Some(15),
    };
    let err = download_update::<fn(u64, u64)>(&client, &trunc_req, None, None)
        .await
        .unwrap_err();
    assert!(
        err.code() == "incomplete_download" || err.code() == "http_error",
        "unexpected error code: {}",
        err.code()
    );
    assert!(!tmp.path().join("trunc.exe.part").exists());
    assert!(!tmp.path().join("trunc.exe").exists());
    trunc_handle.abort();

    let slow_payload = vec![b'B'; 256];
    let (slow_url, slow_handle) = spawn_mock_server(move |_| {
        (
            200,
            "application/octet-stream",
            slow_payload.clone(),
            Some(Duration::from_millis(25)),
            false,
        )
    })
    .await;

    let token = CancelToken::new();
    let token_clone = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(40)).await;
        token_clone.cancel();
    });

    let slow_req = DownloadUpdateRequest {
        tag_name: "v2.15.0".to_string(),
        asset_name: "slow.exe".to_string(),
        download_url: format!("{slow_url}/slow.exe"),
        expected_size: 256,
        checksum_url: None,
        dest_dir: tmp.path().to_string_lossy().into_owned(),
        user_agent: None,
        header_timeout_secs: Some(5),
        stall_timeout_secs: Some(5),
        overall_timeout_secs: Some(15),
    };
    let cancel_err = download_update::<fn(u64, u64)>(&client, &slow_req, Some(&token), None)
        .await
        .unwrap_err();
    assert_eq!(cancel_err.code(), "cancelled");
    assert!(!tmp.path().join("slow.exe.part").exists());
    assert!(!tmp.path().join("slow.exe").exists());
    slow_handle.abort();
}

#[tokio::test]
async fn download_update_rejects_path_traversal_asset_name() {
    let tmp = tempfile::tempdir().unwrap();
    let client = reqwest::Client::new();
    for bad in ["", ".", "..", "../evil.exe", "sub/file.exe", "sub\\file.exe"] {
        let req = DownloadUpdateRequest {
            tag_name: "v2.15.0".to_string(),
            asset_name: bad.to_string(),
            download_url: "http://127.0.0.1:1/bad.exe".to_string(),
            expected_size: 0,
            checksum_url: None,
            dest_dir: tmp.path().to_string_lossy().into_owned(),
            user_agent: None,
            header_timeout_secs: Some(1),
            stall_timeout_secs: Some(1),
            overall_timeout_secs: Some(1),
        };
        let err = download_update::<fn(u64, u64)>(&client, &req, None, None)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "invalid_asset_name", "asset_name={bad:?}");
    }
}
