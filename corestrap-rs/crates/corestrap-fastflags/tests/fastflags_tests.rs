use corestrap_fastflags::{parse_import_json, validate_flag, FastFlagError, FastFlagStore};
use tempfile::TempDir;

#[test]
fn load_missing_file_sets_manual_fullscreen_default() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("ClientSettings/ClientAppSettings.json");

    let mut store = FastFlagStore::new();
    let res = store.load(&path, true).unwrap();
    assert!(!res.existed);
    assert!(res.hash.is_none());
    assert_eq!(store.get_preset("Rendering.ManualFullscreen"), Some("False"));
    assert!(store.is_changed());
}

#[test]
fn save_load_roundtrip_and_dirty_tracking() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("ClientSettings/ClientAppSettings.json");

    let mut store = FastFlagStore::new();
    store.set_value("FIntDebugForceMSAASamples", Some("4".into()));
    store.set_value("FFlagExample", Some("True".into()));
    let saved = store.save(&path).unwrap();
    assert_eq!(saved.count, 2);
    assert!(!store.is_changed());

    let mut reloaded = FastFlagStore::new();
    let loaded = reloaded.load(&path, true).unwrap();
    assert!(loaded.existed);
    assert_eq!(loaded.hash.as_deref(), Some(saved.hash.as_str()));
    assert_eq!(reloaded.get_preset("Rendering.MSAA"), Some("4"));
    // ManualFullscreen was missing so load() defaulted it to False, making it dirty
    assert_eq!(reloaded.get_preset("Rendering.ManualFullscreen"), Some("False"));
    assert!(reloaded.is_changed());

    // Setting same value should keep state clean after saving
    reloaded.save(&path).unwrap();
    assert!(!reloaded.is_changed());
    reloaded.set_value("FIntDebugForceMSAASamples", Some("4".into()));
    assert!(!reloaded.is_changed());
    reloaded.set_value("FIntDebugForceMSAASamples", Some("2".into()));
    assert!(reloaded.is_changed());
    reloaded.set_value("FIntDebugForceMSAASamples", None);
    assert!(reloaded.get_value("FIntDebugForceMSAASamples").is_none());
}

#[test]
fn load_corrupt_json_creates_backup_and_returns_error() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("ClientAppSettings.json");
    std::fs::write(&path, "{ invalid json !!!").unwrap();

    let mut store = FastFlagStore::new();
    let err = store.load(&path, true).unwrap_err();
    assert!(matches!(err, FastFlagError::InvalidJson(_)));
    let bak = dir.path().join("ClientAppSettings.json.bak");
    assert!(bak.exists());
    assert_eq!(std::fs::read_to_string(bak).unwrap(), "{ invalid json !!!");
}

#[test]
fn load_converts_json_bools_and_numbers_to_strings() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("ClientAppSettings.json");
    std::fs::write(
        &path,
        r#"{"FFlagHandleAltEnterFullscreenManually":false,"DFFlagDisableDPIScale":true,"FIntDebugForceMSAASamples":2,"FStringTest":"abc"}"#,
    )
    .unwrap();

    let mut store = FastFlagStore::new();
    store.load(&path, false).unwrap();
    assert!(!store.is_changed());
    assert_eq!(store.get_preset("Rendering.ManualFullscreen"), Some("False"));
    assert_eq!(store.get_preset("Rendering.DisableScaling"), Some("True"));
    assert_eq!(store.get_preset("Rendering.MSAA"), Some("2"));
    assert_eq!(store.get_value("FStringTest"), Some("abc"));
}

#[test]
fn preset_enum_sets_target_and_clears_siblings() {
    let mut store = FastFlagStore::new();
    store.set_preset("Rendering.TextureQuality.OverrideEnabled", Some("True".into()));
    store.set_preset("Rendering.TextureQuality.Level", Some("3".into()));
    store.set_preset_enum("Rendering.TextureQuality", "Level", Some("1".into()));
    assert_eq!(store.get_preset("Rendering.TextureQuality.Level"), Some("1"));
    assert_eq!(store.get_preset("Rendering.TextureQuality.OverrideEnabled"), None);
}

#[test]
fn validate_flag_covers_all_rules() {
    assert!(validate_flag("FFlagTest", "True").valid);
    assert!(validate_flag("DFFlagTest", "false").valid);
    assert_eq!(validate_flag("FFlagTest", "yes").error_code.as_deref(), Some("invalid_bool"));

    assert!(validate_flag("FIntTargetFps", "144").valid);
    assert!(validate_flag("DFIntDelta", "-5").valid);
    assert_eq!(validate_flag("FIntTargetFps", "abc").error_code.as_deref(), Some("invalid_number"));

    assert!(validate_flag("FStringUrl", "https://example.com").valid);
    assert_eq!(validate_flag("BadPrefixFlag", "1").error_code.as_deref(), Some("invalid_prefix"));
    assert_eq!(validate_flag("FFlagBad-Name", "true").error_code.as_deref(), Some("invalid_character"));

    // PlaceFilter and DataCenterFilter
    assert!(validate_flag("FFlagFoo_PlaceFilter", "True;12345;67890").valid);
    assert_eq!(
        validate_flag("FFlagFoo_PlaceFilter", "True").error_code.as_deref(),
        Some("invalid_place_filter")
    );
    assert!(validate_flag("FIntFoo_DataCenterFilter", "42;100").valid);
    assert!(validate_flag("FIntFoo_DataCenterFilter", ";100").valid);
    assert_eq!(
        validate_flag("FIntFoo_DataCenterFilter", "abc;100").error_code.as_deref(),
        Some("invalid_place_filter")
    );
    assert!(validate_flag("FStringFoo_PlaceFilter", "hello;999").valid);
}

#[test]
fn parse_import_json_handles_comments_trailing_commas_and_autocorrect() {
    let raw = r#"
        // leading comment
        "FFlagTest": true,
        /* block comment */
        "FStringUrl": "https://example.com/a//b/*c*/",
        "FIntFps": 120,
        "FStringNull": null,
    "#;
    let map = parse_import_json(raw).unwrap();
    assert_eq!(map.get("FFlagTest").map(String::as_str), Some("True"));
    assert_eq!(map.get("FStringUrl").map(String::as_str), Some("https://example.com/a//b/*c*/"));
    assert_eq!(map.get("FIntFps").map(String::as_str), Some("120"));
    assert!(!map.contains_key("FStringNull"));

    // Extra trailing text after closing brace
    let extra = r#"{"FFlagA": "True"} garbage after"#;
    let map2 = parse_import_json(extra).unwrap();
    assert_eq!(map2.get("FFlagA").map(String::as_str), Some("True"));
}

#[test]
fn all_18_allowlisted_presets_and_manual_fullscreen_preservation() {
    assert_eq!(corestrap_fastflags::PRESET_FLAGS.len(), 18);

    let dir = TempDir::new().unwrap();
    let path = dir.path().join("ClientAppSettings.json");

    let mut store = FastFlagStore::new();
    store.set_preset_enum("Rendering.Mode", "Vulkan", Some("True".into()));
    assert_eq!(store.get_preset("Rendering.Mode.Vulkan"), Some("True"));
    assert_eq!(store.get_preset("Rendering.Mode.D3D11"), None);
    assert_eq!(store.get_preset("Rendering.Mode.OpenGL"), None);

    store.set_preset_enum("Rendering.Mode", "None", None);
    assert_eq!(store.get_preset("Rendering.Mode.Vulkan"), None);
    assert_eq!(store.get_preset("Rendering.Mode.D3D11"), None);
    assert_eq!(store.get_preset("Rendering.Mode.OpenGL"), None);

    store.set_preset("Rendering.CSG.L12", Some("1000".into()));
    store.set_preset("Rendering.CSG.L23", Some("1500".into()));
    store.set_preset("Rendering.CSG.L34", Some("2500".into()));
    store.set_preset("Rendering.CSG.Master", Some("2000".into()));
    assert_eq!(store.get_preset("Rendering.CSG.Master"), Some("2000"));
    assert_eq!(store.get_preset("Rendering.CSG.L12"), Some("1000"));
    assert_eq!(store.get_preset("Rendering.CSG.L23"), Some("1500"));
    assert_eq!(store.get_preset("Rendering.CSG.L34"), Some("2500"));

    store.set_preset("Rendering.CSG", None);
    assert_eq!(store.get_preset("Rendering.CSG.Master"), None);
    assert_eq!(store.get_preset("Rendering.CSG.L12"), None);
    assert_eq!(store.get_preset("Rendering.CSG.L23"), None);
    assert_eq!(store.get_preset("Rendering.CSG.L34"), None);

    store.set_preset("Rendering.ManualFullscreen", Some("True".into()));
    store.save(&path).unwrap();

    let mut reloaded = FastFlagStore::new();
    reloaded.load(&path, false).unwrap();
    assert_eq!(reloaded.get_preset("Rendering.ManualFullscreen"), Some("True"));
    assert!(!reloaded.is_changed());
}
