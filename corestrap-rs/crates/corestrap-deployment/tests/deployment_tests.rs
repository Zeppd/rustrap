use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use corestrap_deployment::{
    fetch_application_settings, fetch_client_version, fetch_file_manifest, fetch_package_manifest,
    parse_file_manifest, parse_package_manifest, probe_optimal_mirror, ApplicationSettingsRequest,
    ClientVersionRequest, DeploymentError, FetchManifestRequest, MirrorCandidate,
    ProbeMirrorsRequest, VERSION_STUDIO_HASH,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_server<F>(handler: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(String) -> (u16, &'static str, Vec<u8>, Option<Duration>) + Send + Sync + 'static,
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

                let (status, content_type, body, delay) = h(path);
                if let Some(d) = delay {
                    tokio::time::sleep(d).await;
                }
                let reason = match status {
                    200 => "OK",
                    401 => "Unauthorized",
                    403 => "Forbidden",
                    404 => "Not Found",
                    500 => "Internal Server Error",
                    _ => "Status",
                };
                let header = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                if socket.write_all(header.as_bytes()).await.is_ok() {
                    let _ = socket.write_all(&body).await;
                }
                let _ = socket.shutdown().await;
            });
        }
    });

    (base_url, join)
}

#[tokio::test]
async fn mirror_racing_picks_fastest_valid_mirror() {
    let (slow_url, slow_h) = spawn_server(|_| {
        (
            200,
            "text/plain",
            VERSION_STUDIO_HASH.as_bytes().to_vec(),
            Some(Duration::from_millis(200)),
        )
    })
    .await;
    let (fast_url, fast_h) = spawn_server(|_| {
        (
            200,
            "text/plain",
            VERSION_STUDIO_HASH.as_bytes().to_vec(),
            None,
        )
    })
    .await;

    let client = reqwest::Client::new();
    let res = probe_optimal_mirror(
        &client,
        &ProbeMirrorsRequest {
            mirrors: Some(vec![
                MirrorCandidate {
                    url: slow_url,
                    priority_ms: 0,
                },
                MirrorCandidate {
                    url: fast_url.clone(),
                    priority_ms: 0,
                },
            ]),
            expected_version_studio: None,
            user_agent: Some("Rustrap-Test".to_string()),
            per_request_timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();

    assert_eq!(res.base_url, fast_url);
    assert!(res.logs.iter().any(|l| l.contains(&fast_url)));
    slow_h.abort();
    fast_h.abort();
}

#[tokio::test]
async fn mirror_racing_falls_back_on_mismatch_and_http_500() {
    let (bad_body_url, bad_h) = spawn_server(|_| (200, "text/plain", b"wrong-version".to_vec(), None)).await;
    let (err_url, err_h) = spawn_server(|_| (500, "text/plain", b"boom".to_vec(), None)).await;
    let (good_url, good_h) = spawn_server(|_| {
        (
            200,
            "text/plain",
            VERSION_STUDIO_HASH.as_bytes().to_vec(),
            None,
        )
    })
    .await;

    let client = reqwest::Client::new();
    let res = probe_optimal_mirror(
        &client,
        &ProbeMirrorsRequest {
            mirrors: Some(vec![
                MirrorCandidate {
                    url: bad_body_url,
                    priority_ms: 0,
                },
                MirrorCandidate {
                    url: err_url,
                    priority_ms: 0,
                },
                MirrorCandidate {
                    url: good_url.clone(),
                    priority_ms: 60,
                },
            ]),
            expected_version_studio: None,
            user_agent: None,
            per_request_timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();

    assert_eq!(res.base_url, good_url);
    bad_h.abort();
    err_h.abort();
    good_h.abort();
}

#[tokio::test]
async fn mirror_racing_returns_error_when_all_fail() {
    let (bad_url, bad_h) = spawn_server(|_| (200, "text/plain", b"bad".to_vec(), None)).await;
    let client = reqwest::Client::new();
    let err = probe_optimal_mirror(
        &client,
        &ProbeMirrorsRequest {
            mirrors: Some(vec![MirrorCandidate {
                url: bad_url,
                priority_ms: 0,
            }]),
            expected_version_studio: None,
            user_agent: None,
            per_request_timeout_secs: Some(5),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "invalid_http_response");
    bad_h.abort();
}

#[tokio::test]
async fn client_version_handles_default_and_custom_channels() {
    let (base_url, h) = spawn_server(|path| {
        if path == "/v2/client-version/WindowsPlayer" {
            let body = serde_json::json!({
                "version": "0.751.0.7511605",
                "clientVersionUpload": "version-default123",
                "bootstrapperVersion": null
            })
            .to_string()
            .into_bytes();
            (200, "application/json", body, None)
        } else if path == "/v2/client-version/WindowsPlayer/channel/z1waflag" {
            let body = serde_json::json!({
                "version": "0.751.0.7511605",
                "clientVersionUpload": "version-custom456",
                "bootstrapperVersion": "1, 0, 0, 1"
            })
            .to_string()
            .into_bytes();
            (200, "application/json", body, None)
        } else {
            (404, "text/plain", b"not found".to_vec(), None)
        }
    })
    .await;

    let client = reqwest::Client::new();
    let def_res = fetch_client_version(
        &client,
        &ClientVersionRequest {
            binary_type: "WindowsPlayer".to_string(),
            channel: "production".to_string(),
            primary_base_url: Some(base_url.clone()),
            fallback_base_url: Some(base_url.clone()),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert_eq!(def_res.client_version_upload, "version-default123");
    assert_eq!(def_res.bootstrapper_version, "");
    assert!(!def_res.used_fallback);

    let custom_res = fetch_client_version(
        &client,
        &ClientVersionRequest {
            binary_type: "WindowsPlayer".to_string(),
            channel: "z1waflag".to_string(),
            primary_base_url: Some(base_url.clone()),
            fallback_base_url: Some(base_url),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert_eq!(custom_res.client_version_upload, "version-custom456");
    assert_eq!(custom_res.bootstrapper_version, "1, 0, 0, 1");
    h.abort();
}

#[tokio::test]
async fn client_version_rejects_bad_channel_without_fallback() {
    let fallback_hits = Arc::new(AtomicUsize::new(0));
    let fb_srv = Arc::clone(&fallback_hits);

    let (primary_url, p_h) = spawn_server(|path| {
        if path.ends_with("/c401") {
            (401, "text/plain", b"unauth".to_vec(), None)
        } else if path.ends_with("/c403") {
            (403, "text/plain", b"forbidden".to_vec(), None)
        } else {
            (404, "text/plain", b"missing".to_vec(), None)
        }
    })
    .await;
    let (fallback_url, f_h) = spawn_server(move |_| {
        fb_srv.fetch_add(1, Ordering::SeqCst);
        (200, "application/json", b"{}".to_vec(), None)
    })
    .await;

    let client = reqwest::Client::new();
    for (ch, expected_code) in [
        ("c401", "invalid_channel_401"),
        ("c403", "invalid_channel_403"),
        ("c404", "invalid_channel_404"),
    ] {
        let err = fetch_client_version(
            &client,
            &ClientVersionRequest {
                binary_type: "WindowsPlayer".to_string(),
                channel: ch.to_string(),
                primary_base_url: Some(primary_url.clone()),
                fallback_base_url: Some(fallback_url.clone()),
                user_agent: None,
                timeout_secs: Some(5),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code(), expected_code);
    }
    assert_eq!(fallback_hits.load(Ordering::SeqCst), 0);

    p_h.abort();
    f_h.abort();
}

#[tokio::test]
async fn client_version_falls_back_on_primary_500() {
    let (primary_url, p_h) = spawn_server(|_| (500, "text/plain", b"err".to_vec(), None)).await;
    let (fallback_url, f_h) = spawn_server(|_| {
        let body = serde_json::json!({
            "version": "0.751.0.7511605",
            "clientVersionUpload": "version-fallback",
            "bootstrapperVersion": "1"
        })
        .to_string()
        .into_bytes();
        (200, "application/json", body, None)
    })
    .await;

    let client = reqwest::Client::new();
    let res = fetch_client_version(
        &client,
        &ClientVersionRequest {
            binary_type: "WindowsPlayer".to_string(),
            channel: "production".to_string(),
            primary_base_url: Some(primary_url),
            fallback_base_url: Some(fallback_url),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();

    assert!(res.used_fallback);
    assert_eq!(res.client_version_upload, "version-fallback");
    assert!(res.logs.iter().any(|l| l.contains("Falling back")));
    p_h.abort();
    f_h.abort();
}

#[tokio::test]
async fn application_settings_fetches_buckets_converts_scalars_and_falls_back() {
    let (primary_url, p_h) = spawn_server(|path| {
        if path == "/v2/settings/application/PCDesktopClient" {
            let body = serde_json::json!({
                "applicationSettings": {
                    "FFlagExample": true,
                    "DFIntTargetFps": 240,
                    "FStringTag": "ok"
                }
            })
            .to_string()
            .into_bytes();
            (200, "application/json", body, None)
        } else {
            (500, "text/plain", b"down".to_vec(), None)
        }
    })
    .await;

    let (fallback_url, f_h) = spawn_server(|path| {
        assert_eq!(path, "/v2/settings/application/PCDesktopClient/bucket/zbeta");
        let body = serde_json::json!({
            "applicationSettings": {
                "FFlagBucket": "True"
            }
        })
        .to_string()
        .into_bytes();
        (200, "application/json", body, None)
    })
    .await;

    let client = reqwest::Client::new();
    let def_res = fetch_application_settings(
        &client,
        &ApplicationSettingsRequest {
            application_name: "PCDesktopClient".to_string(),
            channel: "production".to_string(),
            primary_base_url: Some(primary_url.clone()),
            fallback_base_url: Some(fallback_url.clone()),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert!(!def_res.used_fallback);
    assert_eq!(def_res.application_settings.get("FFlagExample").map(String::as_str), Some("true"));
    assert_eq!(def_res.application_settings.get("DFIntTargetFps").map(String::as_str), Some("240"));
    assert_eq!(def_res.application_settings.get("FStringTag").map(String::as_str), Some("ok"));

    let bucket_res = fetch_application_settings(
        &client,
        &ApplicationSettingsRequest {
            application_name: "PCDesktopClient".to_string(),
            channel: "ZBeta".to_string(),
            primary_base_url: Some(primary_url),
            fallback_base_url: Some(fallback_url),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert!(bucket_res.used_fallback);
    assert_eq!(bucket_res.application_settings.get("FFlagBucket").map(String::as_str), Some("True"));
    p_h.abort();
    f_h.abort();
}

#[tokio::test]
async fn package_manifest_parse_fetch_and_validation() {
    let manifest_text = "v0\r\nRobloxApp.zip\r\nabc123\r\n1024\r\n2048\r\nshaders.zip\r\ndef456\r\n100\r\n200\r\nRobloxPlayerLauncher.exe\r\nzzz999\r\n10\r\n20\r\n";
    let parsed = parse_package_manifest(manifest_text).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].name, "RobloxApp.zip");
    assert_eq!(parsed[0].packed_size, 1024);
    assert_eq!(parsed[0].size, 2048);
    assert_eq!(parsed[1].name, "shaders.zip");

    assert!(matches!(
        parse_package_manifest("v1\nfoo\nbar\n1\n2\n"),
        Err(DeploymentError::InvalidManifest(_))
    ));
    assert!(matches!(
        parse_package_manifest("v0\nfoo\nbar\nnotanint\n2\n"),
        Err(DeploymentError::InvalidManifest(_))
    ));

    let body = manifest_text.as_bytes().to_vec();
    let (base_url, h) = spawn_server(move |_| (200, "text/plain", body.clone(), None)).await;
    let client = reqwest::Client::new();
    let fetched = fetch_package_manifest(
        &client,
        &FetchManifestRequest {
            url: format!("{base_url}/pkg.txt"),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert_eq!(fetched, parsed);
    h.abort();
}

#[tokio::test]
async fn file_manifest_parse_and_fetch_handle_crlf_and_lf() {
    let text = "RobloxPlayerBeta.exe\r\nhash1\r\nAppSettings.xml\nhash2\n";
    let parsed = parse_file_manifest(text);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].name, "RobloxPlayerBeta.exe");
    assert_eq!(parsed[0].signature, "hash1");
    assert_eq!(parsed[1].name, "AppSettings.xml");
    assert_eq!(parsed[1].signature, "hash2");

    let body = text.as_bytes().to_vec();
    let (base_url, h) = spawn_server(move |_| (200, "text/plain", body.clone(), None)).await;
    let client = reqwest::Client::new();
    let fetched = fetch_file_manifest(
        &client,
        &FetchManifestRequest {
            url: format!("{base_url}/files.txt"),
            user_agent: None,
            timeout_secs: Some(5),
        },
    )
    .await
    .unwrap();
    assert_eq!(fetched, parsed);
    h.abort();
}
