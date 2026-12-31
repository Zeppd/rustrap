use std::collections::HashMap;
use std::fs;
use std::path::Path;

use corestrap_downloader::{create_zip, CancelToken, CreateZipRequest, ZipEntrySpec};
use corestrap_files::{
    backup_config, clean_cache, inspect_backup, restore_backup, scan_cache, sync_mods,
    BackupConfigRequest, CleanCacheRequest, FilesError, RestoreConfigRequest, ScanCacheRequest,
    SyncModsRequest,
};

#[test]
fn scan_and_clean_cache_preserves_active_files_and_cleans_empty_dirs() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("Logs");
    let temp_logs = tmp.path().join("TempLogs");
    let temp_updates = tmp.path().join("Updates");
    let nested_updates = temp_updates.join("old_sub");
    let downloads = tmp.path().join("Downloads");

    fs::create_dir_all(&logs).unwrap();
    fs::create_dir_all(&temp_logs).unwrap();
    fs::create_dir_all(&nested_updates).unwrap();
    fs::create_dir_all(&downloads).unwrap();

    let active_log = logs.join("active.log");
    let old_log = logs.join("old.log");
    let temp_log = temp_logs.join("temp.log");
    let running_exe = temp_updates.join("Rustrap.exe");
    let old_installer = nested_updates.join("old.exe");
    let dl_pkg = downloads.join("pkg123");

    fs::write(&active_log, b"keep-active").unwrap();
    fs::write(&old_log, vec![b'L'; 100]).unwrap();
    fs::write(&temp_log, vec![b'T'; 50]).unwrap();
    fs::write(&running_exe, b"keep-running").unwrap();
    fs::write(&old_installer, vec![b'U'; 200]).unwrap();
    fs::write(&dl_pkg, vec![b'D'; 300]).unwrap();

    let scan_req = ScanCacheRequest {
        logs_dir: logs.to_string_lossy().into_owned(),
        temp_logs_dir: temp_logs.to_string_lossy().into_owned(),
        temp_updates_dir: temp_updates.to_string_lossy().into_owned(),
        downloads_dir: downloads.to_string_lossy().into_owned(),
        active_log_path: Some(active_log.to_string_lossy().into_owned()),
        current_process_path: Some(running_exe.to_string_lossy().into_owned()),
    };

    let stats = scan_cache(&scan_req);
    assert_eq!(stats.logs_and_temp_count, 3);
    assert_eq!(stats.logs_and_temp_bytes, 350);
    assert_eq!(stats.downloads_count, 1);
    assert_eq!(stats.downloads_bytes, 300);

    let clean_res = clean_cache(&CleanCacheRequest {
        scan: scan_req,
        clean_logs: true,
        clean_downloads: true,
    });

    assert_eq!(clean_res.deleted_count, 4);
    assert_eq!(clean_res.skipped_count, 0);
    assert_eq!(clean_res.freed_bytes, 650);
    assert_eq!(clean_res.stats.logs_and_temp_count, 0);
    assert_eq!(clean_res.stats.downloads_count, 0);
    assert!(active_log.exists());
    assert!(running_exe.exists());
    assert!(!nested_updates.exists());
}

#[test]
fn backup_inspect_and_restore_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    let src_profiles = src_dir.join("FastFlagProfiles");
    let dst_profiles = dst_dir.join("FastFlagProfiles");
    fs::create_dir_all(&src_profiles).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    let src_settings = src_dir.join("Settings.json");
    let src_ff = src_dir.join("ClientAppSettings.json");
    let src_p1 = src_profiles.join("MyPreset.json");
    fs::write(&src_settings, r#"{"Theme":"Dark"}"#).unwrap();
    fs::write(&src_ff, r#"{"DFIntTaskSchedulerTargetFps":"144"}"#).unwrap();
    fs::write(&src_p1, r#"{"FFlagTest":"True"}"#).unwrap();

    let zip_path = tmp.path().join("backup.zip");
    let backup_res = backup_config(&BackupConfigRequest {
        output_zip_path: zip_path.to_string_lossy().into_owned(),
        settings_path: Some(src_settings.to_string_lossy().into_owned()),
        fastflags_path: Some(src_ff.to_string_lossy().into_owned()),
        fastflag_profiles_dir: Some(src_profiles.to_string_lossy().into_owned()),
    })
    .unwrap();
    assert_eq!(backup_res.files_written, 3);

    let inspected = inspect_backup(&zip_path).unwrap();
    assert_eq!(inspected.files.len(), 3);

    let dst_settings = dst_dir.join("Settings.json");
    let dst_ff = dst_dir.join("ClientAppSettings.json");
    let restore_res = restore_backup(&RestoreConfigRequest {
        zip_path: zip_path.to_string_lossy().into_owned(),
        temp_dir: tmp.path().join("tmp").to_string_lossy().into_owned(),
        settings_path: dst_settings.to_string_lossy().into_owned(),
        fastflags_path: dst_ff.to_string_lossy().into_owned(),
        fastflag_profiles_dir: dst_profiles.to_string_lossy().into_owned(),
    })
    .unwrap();
    assert_eq!(restore_res.files_restored, 3);
    assert_eq!(fs::read_to_string(&dst_settings).unwrap(), r#"{"Theme":"Dark"}"#);
    assert_eq!(fs::read_to_string(dst_profiles.join("MyPreset.json")).unwrap(), r#"{"FFlagTest":"True"}"#);
}

#[test]
fn restore_rejects_invalid_json_without_overwriting_live_config() {
    let tmp = tempfile::tempdir().unwrap();
    let bad_src = tmp.path().join("bad_settings.json");
    fs::write(&bad_src, "{not valid json").unwrap();

    let zip_path = tmp.path().join("bad_backup.zip");
    create_zip(&CreateZipRequest {
        output_path: zip_path.to_string_lossy().into_owned(),
        entries: vec![ZipEntrySpec {
            source_path: bad_src.to_string_lossy().into_owned(),
            entry_name: "Config/Settings.json".to_string(),
        }],
        skip_unreadable: false,
    })
    .unwrap();

    let live_settings = tmp.path().join("live_Settings.json");
    fs::write(&live_settings, r#"{"KeepMe":true}"#).unwrap();

    let err = restore_backup(&RestoreConfigRequest {
        zip_path: zip_path.to_string_lossy().into_owned(),
        temp_dir: tmp.path().join("tmp").to_string_lossy().into_owned(),
        settings_path: live_settings.to_string_lossy().into_owned(),
        fastflags_path: tmp.path().join("ff.json").to_string_lossy().into_owned(),
        fastflag_profiles_dir: tmp.path().join("profiles").to_string_lossy().into_owned(),
    })
    .unwrap_err();

    assert!(matches!(err, FilesError::InvalidJson(_)));
    assert_eq!(fs::read_to_string(&live_settings).unwrap(), r#"{"KeepMe":true}"#);
}

#[test]
fn inspect_backup_filters_unrelated_and_nested_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let dummy = tmp.path().join("dummy.txt");
    fs::write(&dummy, b"x").unwrap();

    let zip_path = tmp.path().join("unrelated.zip");
    create_zip(&CreateZipRequest {
        output_path: zip_path.to_string_lossy().into_owned(),
        entries: vec![
            ZipEntrySpec {
                source_path: dummy.to_string_lossy().into_owned(),
                entry_name: "FastFlagProfiles/nested/sub.json".to_string(),
            },
            ZipEntrySpec {
                source_path: dummy.to_string_lossy().into_owned(),
                entry_name: "Logs/other.log".to_string(),
            },
        ],
        skip_unreadable: false,
    })
    .unwrap();

    let inspected = inspect_backup(&zip_path).unwrap();
    assert!(inspected.files.is_empty());
}

#[test]
fn sync_mods_copies_skips_filters_and_clears_readonly() {
    let tmp = tempfile::tempdir().unwrap();
    let mods_dir = tmp.path().join("Modifications");
    let ver_dir = tmp.path().join("Version");
    fs::create_dir_all(mods_dir.join("ClientSettings")).unwrap();
    fs::create_dir_all(mods_dir.join("content").join("textures")).unwrap();
    fs::create_dir_all(ver_dir.join("content").join("textures")).unwrap();

    fs::write(mods_dir.join("README.txt"), b"delete me").unwrap();
    fs::write(mods_dir.join("test.lock"), b"ignore").unwrap();
    fs::write(mods_dir.join("avatar.mesh"), b"ignore in player").unwrap();
    fs::write(mods_dir.join("ClientSettings").join("ClientAppSettings.json"), b"{}").unwrap();

    let mod_tex = mods_dir.join("content").join("textures").join("sky.png");
    let ver_tex = ver_dir.join("content").join("textures").join("sky.png");
    fs::write(&mod_tex, b"new-sky-bytes").unwrap();
    fs::write(&ver_tex, b"old-sky-bytes").unwrap();
    let mut perms = fs::metadata(&ver_tex).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ver_tex, perms).unwrap();

    let res = sync_mods(
        &SyncModsRequest {
            modifications_dir: mods_dir.to_string_lossy().into_owned(),
            version_dir: ver_dir.to_string_lossy().into_owned(),
            use_fastflag_manager: false,
            is_player_mode: true,
            previous_mod_manifest: vec![],
            package_directory_map: HashMap::new(),
        },
        None,
    )
    .unwrap();

    assert!(res.all_succeeded);
    assert!(!res.cancelled);
    assert!(!mods_dir.join("README.txt").exists());
    assert!(!ver_dir.join("ClientSettings").join("ClientAppSettings.json").exists());
    assert!(!ver_dir.join("test.lock").exists());
    assert!(!ver_dir.join("avatar.mesh").exists());
    assert_eq!(fs::read(&ver_tex).unwrap(), b"new-sky-bytes");
    assert_eq!(res.mod_manifest.len(), 1);

    // Second run with identical content should hit MD5 match skip
    let res2 = sync_mods(
        &SyncModsRequest {
            modifications_dir: mods_dir.to_string_lossy().into_owned(),
            version_dir: ver_dir.to_string_lossy().into_owned(),
            use_fastflag_manager: false,
            is_player_mode: true,
            previous_mod_manifest: res.mod_manifest.clone(),
            package_directory_map: HashMap::new(),
        },
        None,
    )
    .unwrap();
    assert!(res2.logs.iter().any(|l| l.contains("is a match")));
}

#[test]
fn sync_mods_diffs_removed_files_into_restore_map_and_deletes_orphans() {
    let tmp = tempfile::tempdir().unwrap();
    let mods_dir = tmp.path().join("Modifications");
    let ver_dir = tmp.path().join("Version");
    fs::create_dir_all(&mods_dir).unwrap();
    fs::create_dir_all(&ver_dir).unwrap();

    let orphan = ver_dir.join("orphan.txt");
    fs::write(&orphan, b"orphan").unwrap();

    let sep = std::path::MAIN_SEPARATOR;
    let prev_pkg_file = format!("content{sep}fonts{sep}Arial.ttf");
    let mut pkg_map = HashMap::new();
    pkg_map.insert("content-fonts.zip".to_string(), format!("content{sep}fonts{sep}"));

    let res = sync_mods(
        &SyncModsRequest {
            modifications_dir: mods_dir.to_string_lossy().into_owned(),
            version_dir: ver_dir.to_string_lossy().into_owned(),
            use_fastflag_manager: true,
            is_player_mode: true,
            previous_mod_manifest: vec![prev_pkg_file, "orphan.txt".to_string()],
            package_directory_map: pkg_map,
        },
        None,
    )
    .unwrap();

    assert!(!Path::new(&orphan).exists());
    assert_eq!(
        res.packages_to_restore.get("content-fonts.zip").cloned(),
        Some(vec!["Arial.ttf".to_string()])
    );
}

#[test]
fn sync_mods_respects_cancel_token() {
    let tmp = tempfile::tempdir().unwrap();
    let mods_dir = tmp.path().join("Modifications");
    let ver_dir = tmp.path().join("Version");
    fs::create_dir_all(&mods_dir).unwrap();
    fs::write(mods_dir.join("a.txt"), b"hello").unwrap();

    let token = CancelToken::new();
    token.cancel();

    let res = sync_mods(
        &SyncModsRequest {
            modifications_dir: mods_dir.to_string_lossy().into_owned(),
            version_dir: ver_dir.to_string_lossy().into_owned(),
            use_fastflag_manager: true,
            is_player_mode: true,
            previous_mod_manifest: vec![],
            package_directory_map: HashMap::new(),
        },
        Some(&token),
    )
    .unwrap();

    assert!(res.cancelled);
    assert!(!ver_dir.join("a.txt").exists());
}
