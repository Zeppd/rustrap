use std::fs;
use std::time::{Duration, SystemTime};

use rustrap_app::assets::{decode_embedded_logo, EMBEDDED_ICONS};
use rustrap_app::config::{
    format_unix_utc_compact, AccentColor, AppSettings, AppState, BootstrapperIcon, ThemeMode,
};
use rustrap_app::fastflags_ui::{
    MsaaMode, RenderingMode, TextureQuality, BUILTIN_BALANCED_ID, BUILTIN_DEFAULT_ID,
    BUILTIN_HIGH_VISUAL_ID, BUILTIN_PERFORMANCE_ID,
};
use rustrap_app::i18n::{Locale, Strings};
use rustrap_app::mods::{validate_font_file, CursorPreset, ModsState};
use rustrap_app::paths::{AppPaths, PLAYER_EXE_NAME, STUDIO_EXE_NAME};
use rustrap_app::state::{format_bytes, AppModel, AppPage, PendingConfirm, SettingsTab};
use serde_json::json;
use tempfile::TempDir;

#[test]
fn settings_and_state_roundtrip_preserve_csharp_fields() {
    let dir = TempDir::new().unwrap();
    let settings_path = dir.path().join("Settings.json");
    let state_path = dir.path().join("State.json");

    let initial = json!({
        "Theme": 2,
        "Locale": "id-ID",
        "CheckForUpdates": false,
        "ConfirmLaunches": true,
        "BackgroundUpdatesEnabled": true,
        "UseFastFlagManager": true,
        "EnableActivityTracking": true,
        "UseDiscordRichPresence": false,
        "HideRPCButtons": false,
        "ShowAccountOnRichPresence": true,
        "ShowServerDetails": true,
        "UseDisableAppPatch": true,
        "BootstrapperStyle": 4,
        "BootstrapperIcon": 9,
        "BootstrapperTitle": "Rustrap",
        "CustomIntegrations": [{"Name": "Helper", "Location": "C:\\helper.exe", "LaunchArgs": "-x", "AutoClose": false}]
    });
    fs::write(
        &settings_path,
        serde_json::to_string_pretty(&initial).unwrap(),
    )
    .unwrap();

    let (mut settings, warn) = AppSettings::load(&settings_path);
    assert!(warn.is_none());
    assert_eq!(settings.theme, ThemeMode::Dark);
    assert_eq!(settings.locale, "id-ID");
    assert!(!settings.check_for_updates);
    assert!(settings.confirm_launches);
    assert!(settings.background_updates_enabled);
    assert!(!settings.use_discord_rich_presence);
    assert!(!settings.hide_rpc_buttons);
    assert!(settings.show_account_on_rich_presence);
    assert!(settings.show_server_details);
    assert!(settings.use_disable_app_patch);
    assert_eq!(settings.bootstrapper_icon, BootstrapperIcon::IconRustrap);
    assert_eq!(settings.rust_accent, AccentColor::RustOrange);
    assert_eq!(settings.custom_integrations.len(), 1);
    assert_eq!(settings.custom_integrations[0].name, "Helper");
    assert_eq!(
        settings
            .extra
            .get("BootstrapperStyle")
            .and_then(|v| v.as_u64()),
        Some(4)
    );

    settings.theme = ThemeMode::Light;
    settings.rust_accent = AccentColor::Emerald;
    settings.bootstrapper_icon = BootstrapperIcon::Icon2022;
    settings.save(&settings_path).unwrap();

    let raw_saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(raw_saved["Theme"], 1);
    assert_eq!(raw_saved["BootstrapperStyle"], 4);
    assert_eq!(raw_saved["BootstrapperIcon"], 7);
    assert_eq!(raw_saved["RustAccent"], "emerald");
    assert_eq!(raw_saved["CustomIntegrations"][0]["AutoClose"], false);

    // Default accent is omitted for maximum C# cleanliness
    settings.rust_accent = AccentColor::RustOrange;
    settings.save(&settings_path).unwrap();
    let raw_saved2: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert!(raw_saved2.get("RustAccent").is_none());

    // State.json lossless roundtrip
    fs::write(
        &state_path,
        r#"{"ForceReinstall": false, "PromptWebView2Install": true}"#,
    )
    .unwrap();
    let (mut app_state, warn) = AppState::load(&state_path);
    assert!(warn.is_none());
    assert!(!app_state.force_reinstall);
    app_state.force_reinstall = true;
    app_state.save(&state_path).unwrap();
    let raw_state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    assert_eq!(raw_state["ForceReinstall"], true);
    assert_eq!(raw_state["PromptWebView2Install"], true);
}

#[test]
fn settings_missing_and_corrupt_creates_backup_and_defaults() {
    let dir = TempDir::new().unwrap();
    let missing_path = dir.path().join("MissingSettings.json");
    let (missing, warn) = AppSettings::load(&missing_path);
    assert!(warn.is_none());
    assert_eq!(missing.theme, ThemeMode::System);
    assert_eq!(missing.locale, "nil");
    assert!(missing.check_for_updates);
    assert_eq!(missing.bootstrapper_icon, BootstrapperIcon::IconRustrap);

    let corrupt_path = dir.path().join("Settings.json");
    fs::write(&corrupt_path, "{ invalid json !!!").unwrap();
    let (recovered, warn) = AppSettings::load(&corrupt_path);
    assert!(warn.is_some());
    assert_eq!(recovered.theme, ThemeMode::System);
    let backup_path = dir.path().join("Settings.json.bak");
    assert!(backup_path.is_file());
    assert_eq!(fs::read_to_string(backup_path).unwrap(), "{ invalid json !!!");
}

#[test]
fn enums_and_timestamp_parsing() {
    assert_eq!(
        serde_json::from_str::<ThemeMode>("0").unwrap(),
        ThemeMode::System
    );
    assert_eq!(
        serde_json::from_str::<ThemeMode>("\"Light\"").unwrap(),
        ThemeMode::Light
    );
    assert_eq!(
        serde_json::from_str::<ThemeMode>("\"dark\"").unwrap(),
        ThemeMode::Dark
    );
    assert!(serde_json::from_str::<ThemeMode>("9").is_err());

    assert_eq!(
        serde_json::from_str::<BootstrapperIcon>("9").unwrap(),
        BootstrapperIcon::IconRustrap
    );
    assert_eq!(
        serde_json::from_str::<BootstrapperIcon>("\"IconBloxstrap\"").unwrap(),
        BootstrapperIcon::IconBloxstrap
    );
    assert_eq!(
        serde_json::to_string(&BootstrapperIcon::IconCustom).unwrap(),
        "8"
    );
    assert!(serde_json::from_str::<BootstrapperIcon>("99").is_err());

    // 2026-12-27T02:58:00Z = 1798340280? Verify deterministic epoch & known date 2024-02-29T12:34:56Z (1709210096)
    assert_eq!(format_unix_utc_compact(0), "19700101T000000Z");
    assert_eq!(format_unix_utc_compact(1_709_210_096), "20240229T123456Z");
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2.0 KB");
}

#[test]
fn locale_parsing_and_all_strings_non_empty() {
    assert_eq!(Locale::from_setting("id"), Locale::Id);
    assert_eq!(Locale::from_setting("id-ID"), Locale::Id);
    assert_eq!(Locale::from_setting("en-US"), Locale::En);
    assert_eq!(Locale::from_setting("en").toggle(), Locale::Id);

    for loc in [Locale::En, Locale::Id] {
        let s = Strings::for_locale(loc);
        for text in [
            s.badge_preview,
            s.player_title,
            s.studio_title,
            s.btn_launch,
            s.btn_settings,
            s.btn_about,
            s.btn_save,
            s.btn_back,
            s.btn_cancel,
            s.btn_confirm,
            s.btn_discard,
            s.unsaved_changes,
            s.tab_integrations,
            s.tab_behaviour,
            s.tab_mods,
            s.tab_fastflags,
            s.tab_appearance,
            s.tab_shortcuts,
            s.tab_rustrap,
            s.int_enable_activity,
            s.int_enable_rpc,
            s.int_custom_section,
            s.beh_confirm_launches,
            s.beh_force_reinstall,
            s.mods_cursor,
            s.mods_emoji,
            s.mods_custom_font,
            s.ff_profiles_title,
            s.ff_rendering_mode,
            s.ff_csg_master,
            s.ff_editor_title,
            s.app_accent_label,
            s.app_bootstrapper_section,
            s.sc_extract_icons,
            s.rt_backup_title,
            s.rt_export_title,
            s.rt_cache_title,
            s.about_title,
            s.about_credits_body,
        ] {
            assert!(!text.trim().is_empty(), "empty string in locale {loc:?}");
        }
    }
}

#[test]
fn paths_and_roblox_binary_detection() {
    let base = TempDir::new().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::from_base(base.path().to_path_buf(), temp.path().to_path_buf());
    paths.ensure_base_dirs().unwrap();

    assert!(paths.logs.is_dir());
    assert!(paths.modifications.is_dir());
    assert!(paths.temp_updates.is_dir());

    let old_ver = paths.versions.join("version-old");
    let new_ver = paths.versions.join("version-new");
    fs::create_dir_all(&old_ver).unwrap();
    fs::create_dir_all(&new_ver).unwrap();

    let old_exe = old_ver.join(PLAYER_EXE_NAME);
    let new_exe = new_ver.join(PLAYER_EXE_NAME);
    let studio_exe = new_ver.join(STUDIO_EXE_NAME);
    fs::write(&old_exe, b"old").unwrap();
    std::thread::sleep(Duration::from_millis(25));
    fs::write(&new_exe, b"new").unwrap();
    fs::write(&studio_exe, b"studio").unwrap();

    let _ = fs::File::open(&new_exe)
        .and_then(|f| f.set_modified(SystemTime::now() + Duration::from_secs(10)));

    assert_eq!(paths.detect_installed_roblox_player(), Some(new_exe));
    assert_eq!(paths.detect_installed_roblox_studio(), Some(studio_exe));
}

#[test]
fn embedded_logo_decodes_to_256x256_rgba() {
    let logo = decode_embedded_logo().unwrap();
    assert_eq!(logo.width, 256);
    assert_eq!(logo.height, 256);
    assert_eq!(logo.rgba.len(), (256 * 256 * 4) as usize);
}

#[test]
fn integrations_cascade_and_unsaved_guard() {
    let base = TempDir::new().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::from_base(base.path().to_path_buf(), temp.path().to_path_buf());
    let mut model = AppModel::new_with_paths(paths);

    model.settings.show_server_details = true;
    model.settings.use_disable_app_patch = true;
    model.settings.use_discord_rich_presence = true;
    model.settings.hide_rpc_buttons = false;
    model.settings.show_account_on_rich_presence = true;

    model.set_discord_rpc(false);
    assert!(model.settings.hide_rpc_buttons);
    assert!(!model.settings.show_account_on_rich_presence);
    assert!(model.settings.show_server_details);

    model.set_discord_rpc(true);
    model.settings.hide_rpc_buttons = false;
    model.settings.show_account_on_rich_presence = true;
    model.set_activity_tracking(false);
    assert!(!model.settings.show_server_details);
    assert!(!model.settings.use_disable_app_patch);
    assert!(!model.settings.use_discord_rich_presence);
    assert!(model.settings.hide_rpc_buttons);
    assert!(!model.settings.show_account_on_rich_presence);

    // Dirty navigation guard
    model.navigate(AppPage::Settings);
    assert!(model.is_dirty());
    model.request_back_to_launch();
    assert_eq!(model.pending_confirm, PendingConfirm::LeaveUnsaved);

    model.discard_unsaved();
    assert!(!model.is_dirty());
    model.active_tab = SettingsTab::About;
    assert_eq!(model.page, AppPage::Settings);
    assert_eq!(model.active_tab, SettingsTab::About);
    assert!(!model.is_dirty());
    model.request_back_to_launch();
    assert_eq!(model.page, AppPage::LaunchMenu);
}

#[test]
fn fastflags_profiles_presets_clamping_reset_and_editor() {
    let base = TempDir::new().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::from_base(base.path().to_path_buf(), temp.path().to_path_buf());
    let mut model = AppModel::new_with_paths(paths.clone());

    // 4 built-in profiles present
    assert_eq!(model.fastflags.profiles.len(), 4);

    model
        .fastflags
        .apply_profile(&paths, BUILTIN_PERFORMANCE_ID)
        .unwrap();
    assert_eq!(model.fastflags.msaa_mode(), MsaaMode::X1);
    assert_eq!(model.fastflags.texture_quality(), TextureQuality::Level0);
    assert_eq!(model.fastflags.max_grass_distance(), 0);
    assert_eq!(model.fastflags.csg_distance("Rendering.CSG.Master"), 100);

    model
        .fastflags
        .apply_profile(&paths, BUILTIN_BALANCED_ID)
        .unwrap();
    assert_eq!(model.fastflags.msaa_mode(), MsaaMode::X2);
    assert_eq!(model.fastflags.texture_quality(), TextureQuality::Level2);
    assert_eq!(model.fastflags.max_grass_distance(), 300);
    assert_eq!(model.fastflags.min_grass_distance(), 100);
    assert_eq!(model.fastflags.csg_distance("Rendering.CSG.Master"), 2000);

    // Grass mutual clamping
    model.fastflags.set_max_grass_distance(80);
    assert_eq!(model.fastflags.min_grass_distance(), 80);
    model.fastflags.set_min_grass_distance(200);
    assert_eq!(model.fastflags.max_grass_distance(), 200);

    // ExclusiveFullscreen inversion
    model.fastflags.set_exclusive_fullscreen(false);
    assert_eq!(
        model.fastflags.store.get_preset("Rendering.ManualFullscreen"),
        Some("True")
    );
    assert!(!model.fastflags.exclusive_fullscreen());

    // Rendering mode & toggles
    model.fastflags.set_rendering_mode(RenderingMode::Vulkan);
    assert_eq!(model.fastflags.rendering_mode(), RenderingMode::Vulkan);
    model.fastflags.set_frm_quality(12);
    assert_eq!(model.fastflags.frm_quality(), 12);
    model.fastflags.set_frm_quality(0);
    assert!(!model.fastflags.is_preset_set("Rendering.FRMQualityOverride"));
    model.fastflags.set_pause_voxelizer(true);
    model.fastflags.set_gray_sky(true);
    assert!(model.fastflags.pause_voxelizer());
    assert!(model.fastflags.gray_sky());

    // Custom profile save/reject/apply/delete
    assert!(model
        .fastflags
        .save_custom_profile(&paths, "../bad")
        .is_err());
    assert!(model
        .fastflags
        .save_custom_profile(&paths, "Balanced (Medium)")
        .is_err());
    let saved_count = model
        .fastflags
        .save_custom_profile(&paths, "MyCustom")
        .unwrap();
    assert!(saved_count > 0);
    assert_eq!(model.fastflags.profiles.len(), 5);

    model
        .fastflags
        .apply_profile(&paths, BUILTIN_HIGH_VISUAL_ID)
        .unwrap();
    assert_eq!(model.fastflags.texture_quality(), TextureQuality::Level3);
    model
        .fastflags
        .apply_profile(&paths, BUILTIN_DEFAULT_ID)
        .unwrap();
    assert_eq!(model.fastflags.msaa_mode(), MsaaMode::Default);

    model.fastflags.apply_profile(&paths, "MyCustom").unwrap();
    assert_eq!(model.fastflags.rendering_mode(), RenderingMode::Vulkan);
    model
        .fastflags
        .delete_custom_profile(&paths, "MyCustom")
        .unwrap();
    assert_eq!(model.fastflags.profiles.len(), 4);

    // ResetConfiguration snapshot & restore
    let before = model.fastflags.flag_count();
    model.fastflags.set_reset_configuration(true);
    assert_eq!(model.fastflags.flag_count(), 0);
    model.fastflags.set_reset_configuration(false);
    assert_eq!(model.fastflags.flag_count(), before);

    // Editor add/validate/update/JSONC import/delete
    model
        .fastflags
        .add_single_flag("FIntTargetFps", "144")
        .unwrap();
    assert!(model
        .fastflags
        .add_single_flag("BadPrefixFlag", "1")
        .is_err());
    assert!(model
        .fastflags
        .update_flag_value("FIntTargetFps", "not_a_number")
        .is_err());
    model
        .fastflags
        .update_flag_value("FIntTargetFps", "120")
        .unwrap();
    let (applied, skipped, invalid) = model
        .fastflags
        .import_json(
            r#"{
                // comment
                "FIntTargetFps": 240,
                "FFlagCustomTest": true,
            }"#,
            false,
        )
        .unwrap();
    assert_eq!((applied, skipped, invalid.len()), (1, 1, 0));
    assert_eq!(
        model.fastflags.store.get_value("FIntTargetFps"),
        Some("120")
    );
    model.fastflags.delete_flag("FFlagCustomTest");
    assert!(model.fastflags.store.get_value("FFlagCustomTest").is_none());
}

#[test]
fn mods_presets_and_custom_font_validation() {
    let base = TempDir::new().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::from_base(base.path().to_path_buf(), temp.path().to_path_buf());
    paths.ensure_base_dirs().unwrap();

    let mut mods = ModsState::detect(&paths);
    assert!(!mods.is_dirty());
    assert_eq!(mods.cursor, CursorPreset::Default);

    mods.cursor = CursorPreset::From2006;
    mods.old_avatar_bg = true;
    mods.old_character_sounds = true;
    assert!(mods.is_dirty());
    assert!(mods.apply_local(&paths).unwrap().is_none());
    assert!(!mods.is_dirty());

    let detected = ModsState::detect(&paths);
    assert_eq!(detected.cursor, CursorPreset::From2006);
    assert!(detected.old_avatar_bg);
    assert!(detected.old_character_sounds);

    // Custom font validation
    let bad_ext = temp.path().join("bad.txt");
    fs::write(&bad_ext, b"\x00\x01\x00\x00data").unwrap();
    assert!(validate_font_file(&bad_ext).is_err());

    let bad_hdr = temp.path().join("bad.ttf");
    fs::write(&bad_hdr, b"NOTAFONT").unwrap();
    assert!(validate_font_file(&bad_hdr).is_err());

    let good_ttf = temp.path().join("good.ttf");
    fs::write(&good_ttf, b"\x00\x01\x00\x00fontbytes").unwrap();
    assert!(validate_font_file(&good_ttf).is_ok());

    mods.custom_font_source = Some(good_ttf.to_string_lossy().into_owned());
    mods.cursor = CursorPreset::Default;
    mods.old_avatar_bg = false;
    mods.old_character_sounds = false;
    mods.apply_local(&paths).unwrap();
    assert!(paths.custom_font_file().is_file());

    let redetected = ModsState::detect(&paths);
    assert_eq!(redetected.cursor, CursorPreset::Default);
    assert!(!redetected.old_avatar_bg);
    assert!(!redetected.old_character_sounds);
    assert!(redetected.custom_font_source.is_some());

    mods.custom_font_source = None;
    mods.apply_local(&paths).unwrap();
    assert!(!paths.custom_font_file().exists());
}

#[test]
fn shortcuts_extract_icons_roundtrip() {
    let base = TempDir::new().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::from_base(base.path().to_path_buf(), temp.path().to_path_buf());
    let mut model = AppModel::new_with_paths(paths.clone());

    assert!(!model.shortcuts.extract_icons);
    model.shortcuts.extract_icons = true;
    assert!(model.is_dirty());
    model.save_all().unwrap();

    assert!(paths.icons_dir().is_dir());
    for (name, _) in EMBEDDED_ICONS {
        assert!(paths.icons_dir().join(name).is_file(), "missing icon {name}");
    }

    model.shortcuts.extract_icons = false;
    model.save_all().unwrap();
    assert!(!paths.icons_dir().exists());
}

#[test]
fn maintenance_cache_backup_restore_and_export_roundtrip() {
    let base = TempDir::new().unwrap();
    let temp = TempDir::new().unwrap();
    let out = TempDir::new().unwrap();
    let paths = AppPaths::from_base(base.path().to_path_buf(), temp.path().to_path_buf());
    paths.ensure_base_dirs().unwrap();
    fs::create_dir_all(&paths.downloads).unwrap();

    fs::write(paths.logs.join("old.log"), b"hello log").unwrap();
    fs::write(paths.downloads.join("pkg.zip"), b"fake download").unwrap();

    let mut model = AppModel::new_with_paths(paths.clone());
    assert_eq!(model.cache_stats.logs_and_temp_count, 1);
    assert_eq!(model.cache_stats.downloads_count, 1);

    model.settings.theme = ThemeMode::Dark;
    model.fastflags.set_msaa_mode(MsaaMode::X4);
    model
        .fastflags
        .save_custom_profile(&paths, "SavedProf")
        .unwrap();

    let backup_zip = out.path().join("backup.zip");
    let written = model.run_backup_config(&backup_zip).unwrap();
    assert!(written >= 3);

    let inspected = AppModel::inspect_backup_file(&backup_zip).unwrap();
    assert!(inspected.files.iter().any(|f| f.contains("Settings.json")));

    let export_zip = out.path().join("export.zip");
    let exported = model.run_export_data(&export_zip).unwrap();
    assert!(exported.files_written >= 3);

    // Mutate and restore
    model.settings.theme = ThemeMode::Light;
    model.fastflags.set_msaa_mode(MsaaMode::Default);
    model.save_all().unwrap();

    let restored = model.run_restore_config(&backup_zip).unwrap();
    assert!(restored >= 3);
    assert_eq!(model.settings.theme, ThemeMode::Dark);
    assert_eq!(model.fastflags.msaa_mode(), MsaaMode::X4);

    // Clean cache
    let cleaned = model.run_clean_cache().unwrap();
    assert_eq!(cleaned.deleted_count, 2);
    assert_eq!(model.cache_stats.logs_and_temp_count, 0);
    assert_eq!(model.cache_stats.downloads_count, 0);
}

#[test]
fn startup_options_parses_cli_flags() {
    use rustrap_app::bootstrapper::LaunchTarget;
    use rustrap_app::ui::StartupOptions;

    let opts = StartupOptions::from_args(vec![
        "rustrap-app.exe".into(),
        "-player".into(),
        "-force".into(),
        "roblox-player:1+launchmode:play".into(),
    ]);
    assert_eq!(opts.auto_launch, Some(LaunchTarget::Player));
    assert!(opts.force_reinstall);
    assert!(!opts.open_settings);
    assert_eq!(opts.launch_args, vec!["roblox-player:1+launchmode:play"]);

    let opts_settings = StartupOptions::from_args(vec![
        "rustrap-app.exe".into(),
        "-settings".into(),
    ]);
    assert!(opts_settings.open_settings);
    assert!(opts_settings.auto_launch.is_none());
}

#[test]
fn bootstrapper_end_to_end_mock_cdn_install_mod_sync_and_skip_upgrade() {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::sync::Arc;

    use corestrap_deployment::{MirrorCandidate, VERSION_STUDIO_HASH};
    use corestrap_downloader::{create_zip, md5_bytes, CancelToken, CreateZipRequest, ZipEntrySpec};
    use rustrap_app::bootstrapper::{
        run_bootstrapper, BootstrapEvent, BootstrapperConfig, LaunchTarget,
    };
    use rustrap_app::config::DistributionState;

    let work = TempDir::new().unwrap();
    let base = TempDir::new().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = AppPaths::from_base(base.path().to_path_buf(), temp.path().to_path_buf());
    paths.ensure_base_dirs().unwrap();

    // Create a real RobloxApp.zip containing RobloxPlayerBeta.exe + font family JSON
    let fake_exe = work.path().join("RobloxPlayerBeta.exe");
    fs::write(&fake_exe, b"MZ-FAKE-ROBLOX-PLAYER").unwrap();
    let fake_font_family = work.path().join("Arial.json");
    fs::write(
        &fake_font_family,
        r#"{"name":"Arial","faces":[{"name":"Regular","assetId":"rbxasset://fonts/arial.ttf"}]}"#,
    )
    .unwrap();

    let pkg_zip_path = work.path().join("RobloxApp.zip");
    create_zip(&CreateZipRequest {
        output_path: pkg_zip_path.to_string_lossy().into_owned(),
        entries: vec![
            ZipEntrySpec {
                source_path: fake_exe.to_string_lossy().into_owned(),
                entry_name: "RobloxPlayerBeta.exe".into(),
            },
            ZipEntrySpec {
                source_path: fake_font_family.to_string_lossy().into_owned(),
                entry_name: "content/fonts/families/Arial.json".into(),
            },
        ],
        skip_unreadable: false,
    })
    .unwrap();

    let pkg_bytes = fs::read(&pkg_zip_path).unwrap();
    let pkg_md5 = md5_bytes(&pkg_bytes);
    let version_guid = "version-mockplayer001";
    let manifest_body = format!(
        "v0\r\nRobloxApp.zip\r\n{pkg_md5}\r\n{}\r\n{}\r\n",
        pkg_bytes.len(),
        pkg_bytes.len() * 2
    );
    let version_json = format!(
        r#"{{"version":"0.660.0.1","clientVersionUpload":"{version_guid}","bootstrapperVersion":"1.0"}}"#
    );

    let mut routes: HashMap<String, Vec<u8>> = HashMap::new();
    routes.insert("/versionStudio".into(), VERSION_STUDIO_HASH.as_bytes().to_vec());
    routes.insert(
        "/v2/client-version/WindowsPlayer".into(),
        version_json.into_bytes(),
    );
    routes.insert(
        format!("/{version_guid}-rbxPkgManifest.txt"),
        manifest_body.into_bytes(),
    );
    routes.insert(format!("/{version_guid}-RobloxApp.zip"), pkg_bytes);
    let routes = Arc::new(routes);

    // Lightweight local HTTP server
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server_routes = Arc::clone(&routes);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let Ok(n) = stream.read(&mut buf) else {
                continue;
            };
            let req_text = String::from_utf8_lossy(&buf[..n]);
            let req_path = req_text
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, body) = match server_routes.get(req_path) {
                Some(b) => ("200 OK", b.as_slice()),
                None => ("404 Not Found", b"not found".as_slice()),
            };
            let header = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(body);
            let _ = stream.flush();
        }
    });

    // Seed an old version folder + FastFlags + CustomFont to verify cleanup & mod sync
    let stale_dir = paths.versions.join("version-stale999");
    fs::create_dir_all(&stale_dir).unwrap();
    fs::write(stale_dir.join("stale.txt"), b"old").unwrap();

    fs::create_dir_all(paths.fastflags_file.parent().unwrap()).unwrap();
    fs::write(&paths.fastflags_file, r#"{"FIntDebugForceMSAASamples":"4"}"#).unwrap();
    fs::create_dir_all(paths.custom_font_file().parent().unwrap()).unwrap();
    fs::write(paths.custom_font_file(), b"\x00\x01\x00\x00customfont").unwrap();

    let base_url = format!("http://{addr}");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let client = Arc::new(reqwest::Client::builder().build().unwrap());

    let mut cfg = BootstrapperConfig::new(LaunchTarget::Player, paths.clone(), false, true, vec![]);
    cfg.spawn_process = false;
    cfg.mirrors_override = Some(vec![MirrorCandidate {
        url: base_url.clone(),
        priority_ms: 0,
    }]);
    cfg.client_settings_primary_override = Some(base_url.clone());
    cfg.client_settings_fallback_override = Some(base_url.clone());

    // Run 1: fresh install
    let (tx, rx) = mpsc::channel();
    rt.block_on(run_bootstrapper(
        Arc::clone(&client),
        cfg.clone(),
        CancelToken::new(),
        tx,
        Arc::new(|| {}),
    ));

    let events: Vec<BootstrapEvent> = rx.try_iter().collect();
    let finished = events.iter().find_map(|e| match e {
        BootstrapEvent::Finished {
            version_guid,
            exe_path,
            skipped_upgrade,
            ..
        } => Some((version_guid.clone(), exe_path.clone(), *skipped_upgrade)),
        _ => None,
    });
    let (guid, exe_path, skipped) = finished.expect("expected Finished event on fresh install");
    assert_eq!(guid, version_guid);
    assert!(!skipped);
    assert!(exe_path.is_file());
    assert!(paths.versions.join(version_guid).join("AppSettings.xml").is_file());
    assert!(paths
        .versions
        .join(version_guid)
        .join("ClientSettings")
        .join("ClientAppSettings.json")
        .is_file());
    assert!(!stale_dir.exists(), "old version folder should be cleaned up");

    // Verify CustomFont family manifest was rewritten
    let synced_font_family = fs::read_to_string(
        paths
            .versions
            .join(version_guid)
            .join("content")
            .join("fonts")
            .join("families")
            .join("Arial.json"),
    )
    .unwrap();
    assert!(synced_font_family.contains("rbxasset://fonts/CustomFont.ttf"));

    let (dist_state, warn) = DistributionState::load(&paths.player_state_file());
    assert!(warn.is_none());
    assert_eq!(dist_state.version_guid, version_guid);
    assert_eq!(
        dist_state.package_hashes.get("RobloxApp.zip").map(String::as_str),
        Some(pkg_md5.as_str())
    );

    // Run 2: already up to date -> skips upgrade
    let (tx2, rx2) = mpsc::channel();
    rt.block_on(run_bootstrapper(
        Arc::clone(&client),
        cfg,
        CancelToken::new(),
        tx2,
        Arc::new(|| {}),
    ));
    let events2: Vec<BootstrapEvent> = rx2.try_iter().collect();
    let skipped2 = events2.iter().find_map(|e| match e {
        BootstrapEvent::Finished {
            skipped_upgrade, ..
        } => Some(*skipped_upgrade),
        _ => None,
    });
    assert_eq!(skipped2, Some(true));
}

#[test]
fn rust_ui_version_is_1_0() {
    assert_eq!(rustrap_app::config::APP_VERSION, "1.0");
}

#[test]
fn installer_detect_install_and_uninstall_roundtrip() {
    use rustrap_app::installer::{
        detect_install_context, perform_install, perform_uninstall, InstallContext, InstallOptions,
        UninstallOptions, INSTALLED_EXE_NAME,
    };
    use rustrap_app::ui::StartupOptions;

    // CLI flags
    let inst_opts = StartupOptions::from_args(vec!["Rustrap.exe".into(), "-install".into()]);
    assert!(inst_opts.force_installer);
    let uninst_opts = StartupOptions::from_args(vec!["Rustrap.exe".into(), "-uninstall".into()]);
    assert!(uninst_opts.uninstall_mode);
    let port_opts = StartupOptions::from_args(vec!["Rustrap.exe".into(), "--portable".into()]);
    assert!(port_opts.portable_mode);

    let base = TempDir::new().unwrap();
    let temp = TempDir::new().unwrap();
    let src_dir = TempDir::new().unwrap();
    let paths = AppPaths::from_base(base.path().to_path_buf(), temp.path().to_path_buf());

    let fake_installer = src_dir.path().join("Rustrap-v2.2.exe");
    fs::write(&fake_installer, b"FAKE_RUSTRAP_BINARY").unwrap();

    // Fresh install detected when installed exe does not exist
    assert_eq!(
        detect_install_context(&fake_installer, &paths),
        InstallContext::FreshInstall
    );

    // Perform install (without touching host registry/shortcuts on non-Windows, and disabled on Windows test)
    let opts = InstallOptions {
        install_dir: paths.base.clone(),
        create_desktop_shortcut: false,
        create_start_menu_shortcut: false,
        register_roblox_protocol: false,
        register_windows_uninstall: false,
    };
    let res = perform_install(&fake_installer, &opts).unwrap();
    assert!(res.installed_exe.is_file());
    assert_eq!(
        res.installed_exe.file_name().and_then(|s| s.to_str()),
        Some(INSTALLED_EXE_NAME)
    );

    // Running from installed exe -> Installed
    assert_eq!(
        detect_install_context(&res.installed_exe, &paths),
        InstallContext::Installed
    );

    // Running from external installer again -> Upgrade
    assert!(matches!(
        detect_install_context(&fake_installer, &paths),
        InstallContext::Upgrade { .. }
    ));

    // Seed config + runtime files, then uninstall keeping config
    fs::create_dir_all(&paths.logs).unwrap();
    fs::write(paths.logs.join("test.log"), b"log").unwrap();
    fs::write(&paths.settings_file, b"{}").unwrap();

    perform_uninstall(
        &UninstallOptions {
            install_dir: paths.base.clone(),
            keep_config: true,
        },
        &paths,
    )
    .unwrap();
    assert!(!paths.logs.exists());
    assert!(paths.settings_file.is_file());
}

#[test]
fn watcher_mode_flag_detection() {
    use rustrap_app::watcher::{is_watcher_mode, trim_process_memory};

    assert!(is_watcher_mode(["Rustrap.exe", "--watcher"]));
    assert!(is_watcher_mode(["Rustrap.exe", "-WATCHER"]));
    assert!(!is_watcher_mode(["Rustrap.exe", "-settings"]));
    assert!(!is_watcher_mode(["Rustrap.exe"]));
    trim_process_memory();
}

#[test]
fn session_helpers_split_args_and_tray_tooltip() {
    use rustrap_app::session::{split_launch_args, ActiveSessionInfo};

    assert_eq!(
        split_launch_args(r#"--flag "hello world" -v"#),
        vec!["--flag", "hello world", "-v"]
    );
    assert!(split_launch_args("   ").is_empty());

    let mut info = ActiveSessionInfo::default();
    assert_eq!(info.tray_tooltip(), "Rustrap");

    info.running = true;
    assert_eq!(info.tray_tooltip(), "Rustrap - Roblox running");

    info.in_game = true;
    info.game_name = "Natural Disaster Survival".into();
    assert_eq!(info.tray_tooltip(), "Rustrap - Natural Disaster Survival");

    info.server_location = Some("Singapore, SG".into());
    assert_eq!(
        info.tray_tooltip(),
        "Rustrap - Natural Disaster Survival (Singapore, SG)"
    );
}

#[test]
fn session_handle_tracks_game_join_server_location_and_leave() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use rustrap_app::session::{SessionConfig, SessionEvent, SessionHandle};

    // Mock HTTP server serving Roblox Games API, Thumbnails API, and ipinfo
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            if n == 0 {
                continue;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");

            let body = if path.starts_with("/v1/games") {
                r#"{"data":[{"id":999,"rootPlaceId":189707,"name":"Test Place","description":"","sourceName":"Test Place","sourceDescription":"","creator":{"id":1,"name":"Stickmasterluke","type":"User","isRNVAccount":false,"hasVerifiedBadge":true},"price":null,"allowedGearGenres":[],"allowedGearCategories":[],"isGenreEnforced":false,"copyingAllowed":false,"playing":100,"visits":1000,"maxPlayers":30,"created":"","updated":"","studioAccessToApisAllowed":false,"createVipServersAllowed":false,"universeAvatarType":"","genre":"","isAllGenre":false,"isFavoritedByUser":false,"favoritedCount":0}]}"#
            } else if path.starts_with("/v1/games/icons") {
                r#"{"data":[{"targetId":999,"state":"Completed","imageUrl":"https://tr.rbxcdn.com/icon.png"}]}"#
            } else if path.contains("/json") {
                r#"{"city":"Jakarta","region":"Jakarta","country":"ID"}"#
            } else {
                r#"{"data":[]}"#
            };

            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });

    let temp = TempDir::new().unwrap();
    let log_file = temp.path().join("0.650.0_Player_1234_last.log");
    fs::write(&log_file, "").unwrap();

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap(),
    );
    let client = Arc::new(reqwest::Client::builder().build().unwrap());

    let cfg = SessionConfig {
        enable_activity_tracking: true,
        use_discord_rich_presence: false,
        hide_rpc_buttons: false,
        show_account_on_rich_presence: false,
        show_server_details: true,
        custom_integrations: Vec::new(),
        roblox_logs_dir: None,
        log_file_override: Some(log_file.clone()),
        session_log_file: Some(temp.path().join("session.log")),
        monitor_roblox_process: false,
        rpc_endpoint_override: None,
        games_base_url_override: Some(base_url.clone()),
        users_base_url_override: Some(base_url.clone()),
        thumbnails_base_url_override: Some(base_url.clone()),
        ipinfo_base_url_override: Some(base_url),
    };

    let handle = SessionHandle::start(rt, client, cfg, None, Arc::new(|| {}));

    // Give tailer a brief moment to open the log file, then append Roblox log lines
    std::thread::sleep(Duration::from_millis(120));
    {
        let mut f = fs::OpenOptions::new().append(true).open(&log_file).unwrap();
        writeln!(
            f,
            "2026-12-27T01:00:01Z [FLog::Output] ! Joining game '11111111-1111-1111-1111-111111111111' place 189707 at 128.116.1.5"
        )
        .unwrap();
        writeln!(
            f,
            "2026-12-27T01:00:02Z [FLog::GameJoinLoadTime] Report game_join_loadtime: universeid:999,userid:42,referral_page:GamesList"
        )
        .unwrap();
        writeln!(
            f,
            "2026-12-27T01:00:03Z [FLog::Network] Replicator created: serverId: 128.116.1.5|50000"
        )
        .unwrap();
    }

    let deadline = Instant::now() + Duration::from_secs(6);
    let mut got_in_game = false;
    while Instant::now() < deadline {
        if let Some(ev) = handle.try_recv() {
            if let SessionEvent::InGame {
                place_id,
                game_name,
                server_location,
                ..
            } = ev
            {
                assert_eq!(place_id, 189707);
                assert_eq!(game_name, "Test Place");
                assert_eq!(server_location.as_deref(), Some("Jakarta, ID"));
                got_in_game = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(got_in_game, "expected SessionEvent::InGame");

    handle.stop();
}
