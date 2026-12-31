use std::io::{Cursor, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use corestrap_downloader::{
    create_zip, download_package, download_packages_batch, extract_package, md5_bytes, md5_file,
    CancelToken, CreateZipRequest, DownloadError, DownloadRequest, ExtractError, ExtractRequest,
    ZipEntrySpec,
};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

async fn spawn_mock_server<F>(handler: F) -> String
where
    F: Fn(String, usize) -> (u16, Vec<u8>, u64) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let counter = Arc::new(AtomicUsize::new(0));
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let h = Arc::clone(&handler);
            let cnt = Arc::clone(&counter);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let attempt = cnt.fetch_add(1, Ordering::SeqCst);
                let (status, body, delay_ms) = h(path, attempt);
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    500 => "Internal Server Error",
                    _ => "Status",
                };
                let header = format!(
                    "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    status,
                    reason,
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                if delay_ms > 0 {
                    for chunk in body.chunks(8) {
                        let _ = socket.write_all(chunk).await;
                        let _ = socket.flush().await;
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    }
                } else {
                    let _ = socket.write_all(&body).await;
                }
                let _ = socket.shutdown().await;
            });
        }
    });

    format!("http://{}", addr)
}

#[test]
fn md5_bytes_and_file_match_known_vector() {
    assert_eq!(md5_bytes(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5_bytes(b"hello world"), "5eb63bbbe01eeed093cb22bb8f5acdc3");

    let dir = TempDir::new().unwrap();
    let file_path = dir.path().join("sample.bin");
    let data = vec![b'A'; 150_000]; // larger than 64KB chunk buffer
    std::fs::write(&file_path, &data).unwrap();
    assert_eq!(md5_file(&file_path).unwrap(), md5_bytes(&data));
}

#[tokio::test]
async fn download_success_cached_and_corrupted_redownload() {
    let payload = b"roblox-package-payload-1234567890".to_vec();
    let expected = md5_bytes(&payload);
    let payload_clone = payload.clone();
    let base = spawn_mock_server(move |_, _| (200, payload_clone.clone(), 0)).await;

    let dir = TempDir::new().unwrap();
    let dest = dir.path().join("downloads").join(&expected);
    let client = reqwest::Client::new();

    let deltas = Arc::new(std::sync::Mutex::new(Vec::<i64>::new()));
    let d_cb = Arc::clone(&deltas);
    let req = DownloadRequest {
        url: format!("{}/pkg.zip", base),
        download_path: dest.to_string_lossy().into_owned(),
        roblox_cache_path: None,
        expected_md5: expected.to_ascii_uppercase(),
        packed_size: payload.len() as u64,
        max_retries: 3,
        http_fallback: false,
    };

    let res = download_package(&client, &req, None, Some(move |d, _| d_cb.lock().unwrap().push(d)))
        .await
        .unwrap();
    assert_eq!(res.status, "downloaded");
    assert_eq!(res.md5, expected);
    assert_eq!(std::fs::read(&dest).unwrap(), payload);
    assert_eq!(deltas.lock().unwrap().iter().sum::<i64>(), payload.len() as i64);

    // Cached skip
    let res_cached = download_package(&client, &req, None, None::<fn(i64, u64)>)
        .await
        .unwrap();
    assert_eq!(res_cached.status, "cached");

    // Corrupt local cache -> should redownload
    std::fs::write(&dest, b"corrupted").unwrap();
    let res_re = download_package(&client, &req, None, None::<fn(i64, u64)>)
        .await
        .unwrap();
    assert_eq!(res_re.status, "downloaded");
    assert_eq!(std::fs::read(&dest).unwrap(), payload);
}

#[tokio::test]
async fn download_copies_from_roblox_cache_when_valid() {
    let payload = b"shared-roblox-cache-bytes".to_vec();
    let expected = md5_bytes(&payload);
    let dir = TempDir::new().unwrap();
    let rbx_cache = dir.path().join("roblox_cache").join(&expected);
    std::fs::create_dir_all(rbx_cache.parent().unwrap()).unwrap();
    std::fs::write(&rbx_cache, &payload).unwrap();

    let dest = dir.path().join("corestrap_cache").join(&expected);
    let client = reqwest::Client::new();
    let req = DownloadRequest {
        url: "http://127.0.0.1:1/unreachable".into(),
        download_path: dest.to_string_lossy().into_owned(),
        roblox_cache_path: Some(rbx_cache.to_string_lossy().into_owned()),
        expected_md5: expected.clone(),
        packed_size: payload.len() as u64,
        max_retries: 1,
        http_fallback: false,
    };

    let res = download_package(&client, &req, None, None::<fn(i64, u64)>)
        .await
        .unwrap();
    assert_eq!(res.status, "copied_from_roblox");
    assert_eq!(std::fs::read(&dest).unwrap(), payload);
}

#[tokio::test]
async fn download_checksum_mismatch_fails_immediately_and_rolls_back() {
    let calls = Arc::new(AtomicUsize::new(0));
    let c_clone = Arc::clone(&calls);
    let base = spawn_mock_server(move |_, _| {
        c_clone.fetch_add(1, Ordering::SeqCst);
        (200, b"wrong-content-bytes".to_vec(), 0)
    })
    .await;

    let dir = TempDir::new().unwrap();
    let dest = dir.path().join("bad.zip");
    let client = reqwest::Client::new();
    let total_sum = Arc::new(std::sync::Mutex::new(0i64));
    let t_cb = Arc::clone(&total_sum);

    let req = DownloadRequest {
        url: format!("{}/bad.zip", base),
        download_path: dest.to_string_lossy().into_owned(),
        roblox_cache_path: None,
        expected_md5: "00000000000000000000000000000000".into(),
        packed_size: 19,
        max_retries: 5,
        http_fallback: false,
    };

    let err = download_package(&client, &req, None, Some(move |d, _| *t_cb.lock().unwrap() += d))
        .await
        .unwrap_err();
    assert!(matches!(err, DownloadError::ChecksumFailed { .. }));
    assert_eq!(calls.load(Ordering::SeqCst), 1); // no retry on checksum mismatch
    assert!(!dest.exists());
    assert_eq!(*total_sum.lock().unwrap(), 0); // progress rolled back cleanly
}

#[tokio::test]
async fn download_retries_on_transient_500_then_succeeds() {
    let payload = b"recovered-after-retry".to_vec();
    let expected = md5_bytes(&payload);
    let p_clone = payload.clone();
    let base = spawn_mock_server(move |_, attempt| {
        if attempt < 2 {
            (500, b"temp fail".to_vec(), 0)
        } else {
            (200, p_clone.clone(), 0)
        }
    })
    .await;

    let dir = TempDir::new().unwrap();
    let dest = dir.path().join("retry.zip");
    let client = reqwest::Client::new();
    let req = DownloadRequest {
        url: format!("{}/retry.zip", base),
        download_path: dest.to_string_lossy().into_owned(),
        roblox_cache_path: None,
        expected_md5: expected.clone(),
        packed_size: payload.len() as u64,
        max_retries: 4,
        http_fallback: false,
    };

    let res = download_package(&client, &req, None, None::<fn(i64, u64)>)
        .await
        .unwrap();
    assert_eq!(res.status, "downloaded");
    assert_eq!(res.md5, expected);
}

#[tokio::test]
async fn download_cancels_mid_stream() {
    let payload = vec![b'x'; 256];
    let expected = md5_bytes(&payload);
    let p_clone = payload.clone();
    let base = spawn_mock_server(move |_, _| (200, p_clone.clone(), 30)).await;

    let dir = TempDir::new().unwrap();
    let dest = dir.path().join("cancel.zip");
    let cancel = CancelToken::new();
    let cancel_trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(60)).await;
        cancel_trigger.cancel();
    });

    let client = reqwest::Client::new();
    let req = DownloadRequest {
        url: format!("{}/slow.zip", base),
        download_path: dest.to_string_lossy().into_owned(),
        roblox_cache_path: None,
        expected_md5: expected,
        packed_size: payload.len() as u64,
        max_retries: 3,
        http_fallback: false,
    };

    let err = download_package(&client, &req, Some(&cancel), None::<fn(i64, u64)>)
        .await
        .unwrap_err();
    assert!(matches!(err, DownloadError::Cancelled));
    assert!(!dest.exists());
}

#[tokio::test]
async fn download_batch_parallel_preserves_order() {
    let p1 = b"first-package-data".to_vec();
    let p2 = b"second-package-data-longer".to_vec();
    let p3 = b"third".to_vec();
    let (h1, h2, h3) = (md5_bytes(&p1), md5_bytes(&p2), md5_bytes(&p3));
    let (c1, c2, c3) = (p1.clone(), p2.clone(), p3.clone());
    let base = spawn_mock_server(move |path, _| match path.as_str() {
        "/1" => (200, c1.clone(), 0),
        "/2" => (200, c2.clone(), 0),
        "/3" => (200, c3.clone(), 0),
        _ => (404, b"nope".to_vec(), 0),
    })
    .await;

    let dir = TempDir::new().unwrap();
    let reqs = vec![
        DownloadRequest {
            url: format!("{}/1", base),
            download_path: dir.path().join("1").to_string_lossy().into_owned(),
            roblox_cache_path: None,
            expected_md5: h1.clone(),
            packed_size: p1.len() as u64,
            max_retries: 2,
            http_fallback: false,
        },
        DownloadRequest {
            url: format!("{}/2", base),
            download_path: dir.path().join("2").to_string_lossy().into_owned(),
            roblox_cache_path: None,
            expected_md5: h2.clone(),
            packed_size: p2.len() as u64,
            max_retries: 2,
            http_fallback: false,
        },
        DownloadRequest {
            url: format!("{}/3", base),
            download_path: dir.path().join("3").to_string_lossy().into_owned(),
            roblox_cache_path: None,
            expected_md5: h3.clone(),
            packed_size: p3.len() as u64,
            max_retries: 2,
            http_fallback: false,
        },
    ];

    let client = Arc::new(reqwest::Client::new());
    let results = download_packages_batch(client, reqs, 3, None, None::<fn(i64, u64)>)
        .await
        .unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].md5, h1);
    assert_eq!(results[1].md5, h2);
    assert_eq!(results[2].md5, h3);
}

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in entries {
            writer.start_file(*name, opts).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn extract_normal_windows_paths_and_filter() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("pkg.zip");
    let data = build_zip(&[
        (r"content\fonts\arial.ttf", b"fontdata"),
        (r"content\textures\logo(1).png", b"pngdata"),
        (r"content/sounds/jump.mp3", b"mp3data"),
    ]);
    std::fs::write(&zip_path, data).unwrap();

    // Full extraction
    let dest_all = dir.path().join("all");
    let res = extract_package(
        &ExtractRequest {
            zip_path: zip_path.to_string_lossy().into_owned(),
            dest_dir: dest_all.to_string_lossy().into_owned(),
            files: None,
            ignore_ttf_errors: true,
        },
        None,
    )
    .unwrap();
    assert_eq!(res.extracted_files, 3);
    assert!(res.all_succeeded);
    assert_eq!(std::fs::read(dest_all.join("content/fonts/arial.ttf")).unwrap(), b"fontdata");
    assert_eq!(std::fs::read(dest_all.join("content/textures/logo(1).png")).unwrap(), b"pngdata");

    // Filtered extraction (case-insensitive + backslash + parentheses)
    let dest_filt = dir.path().join("filtered");
    let res_filt = extract_package(
        &ExtractRequest {
            zip_path: zip_path.to_string_lossy().into_owned(),
            dest_dir: dest_filt.to_string_lossy().into_owned(),
            files: Some(vec![r"Content\Textures\Logo(1).png".into()]),
            ignore_ttf_errors: true,
        },
        None,
    )
    .unwrap();
    assert_eq!(res_filt.extracted_files, 1);
    assert!(dest_filt.join("content/textures/logo(1).png").exists());
    assert!(!dest_filt.join("content/sounds/jump.mp3").exists());
}

#[test]
fn extract_rejects_zip_slip() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("evil.zip");
    let data = build_zip(&[("../../outside.txt", b"pwned")]);
    std::fs::write(&zip_path, data).unwrap();

    let dest = dir.path().join("out");
    let err = extract_package(
        &ExtractRequest {
            zip_path: zip_path.to_string_lossy().into_owned(),
            dest_dir: dest.to_string_lossy().into_owned(),
            files: None,
            ignore_ttf_errors: true,
        },
        None,
    )
    .unwrap_err();
    assert!(matches!(err, ExtractError::ZipSlip(_)));
    assert!(!dir.path().parent().unwrap().join("outside.txt").exists());
}

#[test]
fn extract_tolerates_unwritable_ttf_as_warning() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("fonts.zip");
    let data = build_zip(&[
        ("fonts/bad.ttf", b"font"),
        ("other.txt", b"ok"),
    ]);
    std::fs::write(&zip_path, data).unwrap();

    let dest = dir.path().join("out");
    // Create a directory where fonts/bad.ttf file needs to be written to force an IO error
    std::fs::create_dir_all(dest.join("fonts/bad.ttf")).unwrap();

    let res = extract_package(
        &ExtractRequest {
            zip_path: zip_path.to_string_lossy().into_owned(),
            dest_dir: dest.to_string_lossy().into_owned(),
            files: None,
            ignore_ttf_errors: true,
        },
        None,
    )
    .unwrap();
    assert_eq!(res.extracted_files, 1);
    assert!(!res.all_succeeded);
    assert_eq!(res.warnings.len(), 1);
    assert_eq!(std::fs::read(dest.join("other.txt")).unwrap(), b"ok");
}

#[test]
fn create_zip_and_extract_roundtrip() {
    let dir = TempDir::new().unwrap();
    let src_cfg = dir.path().join("Settings.json");
    let src_xml = dir.path().join("Theme.xml");
    std::fs::write(&src_cfg, b"{\"theme\":\"dark\"}").unwrap();
    std::fs::write(&src_xml, b"<Theme/>").unwrap();

    let zip_path = dir.path().join("out.zip");
    // Pre-create stale archive to verify overwrite behavior
    std::fs::write(&zip_path, b"stale").unwrap();

    let created = create_zip(&CreateZipRequest {
        output_path: zip_path.to_string_lossy().into_owned(),
        entries: vec![
            ZipEntrySpec {
                source_path: src_cfg.to_string_lossy().into_owned(),
                entry_name: r"Config\Settings.json".to_string(),
            },
            ZipEntrySpec {
                source_path: src_xml.to_string_lossy().into_owned(),
                entry_name: "Theme.xml".to_string(),
            },
        ],
        skip_unreadable: false,
    })
    .unwrap();
    assert_eq!(created.files_written, 2);
    assert!(created.warnings.is_empty());

    let dest = dir.path().join("extracted");
    let extracted = extract_package(
        &ExtractRequest {
            zip_path: zip_path.to_string_lossy().into_owned(),
            dest_dir: dest.to_string_lossy().into_owned(),
            files: None,
            ignore_ttf_errors: false,
        },
        None,
    )
    .unwrap();
    assert_eq!(extracted.extracted_files, 2);
    assert!(extracted.all_succeeded);
    assert_eq!(
        std::fs::read(dest.join("Config/Settings.json")).unwrap(),
        b"{\"theme\":\"dark\"}"
    );
    assert_eq!(std::fs::read(dest.join("Theme.xml")).unwrap(), b"<Theme/>");
}

#[test]
fn create_zip_skips_unreadable_and_rejects_zip_slip() {
    let dir = TempDir::new().unwrap();
    let src_ok = dir.path().join("ok.log");
    let src_missing = dir.path().join("missing.log");
    std::fs::write(&src_ok, b"hello").unwrap();

    let zip_path = dir.path().join("partial.zip");
    let res = create_zip(&CreateZipRequest {
        output_path: zip_path.to_string_lossy().into_owned(),
        entries: vec![
            ZipEntrySpec {
                source_path: src_ok.to_string_lossy().into_owned(),
                entry_name: "Logs/ok.log".to_string(),
            },
            ZipEntrySpec {
                source_path: src_missing.to_string_lossy().into_owned(),
                entry_name: "Logs/missing.log".to_string(),
            },
        ],
        skip_unreadable: true,
    })
    .unwrap();
    assert_eq!(res.files_written, 1);
    assert_eq!(res.warnings.len(), 1);

    let err = create_zip(&CreateZipRequest {
        output_path: dir.path().join("evil.zip").to_string_lossy().into_owned(),
        entries: vec![ZipEntrySpec {
            source_path: src_ok.to_string_lossy().into_owned(),
            entry_name: "../escape.log".to_string(),
        }],
        skip_unreadable: false,
    })
    .unwrap_err();
    assert!(matches!(err, ExtractError::ZipSlip(_)));
    assert!(!dir.path().join("evil.zip").exists());
    assert!(!dir.path().join("evil.zip.tmp").exists());
}
