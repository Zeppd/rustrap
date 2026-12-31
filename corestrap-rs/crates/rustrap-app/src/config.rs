use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

pub const APP_VERSION: &str = "1.0";
pub const GITHUB_REPO: &str = "Zeppd/rustrap";
pub const GITHUB_URL: &str = "https://github.com/Zeppd/rustrap";
pub const ISSUES_URL: &str = "https://github.com/Zeppd/rustrap/issues";
pub const RELEASES_URL: &str = "https://github.com/Zeppd/rustrap/releases/latest";
pub const HELP_URL: &str = "https://corestrap.app/wiki/help/";
pub const DISCORD_URL: &str = "https://discord.gg/nKjV3mGq6R";
pub const ROBLOX_COMMUNITY_URL: &str = "https://www.roblox.com/communities/32380007/Corestrap";
pub const CORESTRAP_URL: &str = "https://github.com/selvoxel/corestrap";
pub const ALLOWLIST_URL: &str =
    "https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569";
pub const MODDING_HELP_URL: &str = "https://corestrap.app/wiki/features/modding/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    System = 0,
    Light = 1,
    Dark = 2,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];

    pub fn as_int(self) -> u64 {
        match self {
            ThemeMode::System => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            ThemeMode::System => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::System,
        }
    }
}

impl Serialize for ThemeMode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.as_int())
    }
}

impl<'de> Deserialize<'de> for ThemeMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ThemeVisitor;

        impl<'de> de::Visitor<'de> for ThemeVisitor {
            type Value = ThemeMode;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("theme integer (0, 1, 2) or string (Default, System, Light, Dark)")
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<ThemeMode, E> {
                match value {
                    0 => Ok(ThemeMode::System),
                    1 => Ok(ThemeMode::Light),
                    2 => Ok(ThemeMode::Dark),
                    other => Err(E::custom(format!("Unknown Theme enum integer: {other}"))),
                }
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<ThemeMode, E> {
                if value < 0 {
                    return Err(E::custom(format!("Negative Theme enum integer: {value}")));
                }
                self.visit_u64(value as u64)
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<ThemeMode, E> {
                match value.trim().to_ascii_lowercase().as_str() {
                    "default" | "system" | "0" => Ok(ThemeMode::System),
                    "light" | "1" => Ok(ThemeMode::Light),
                    "dark" | "2" => Ok(ThemeMode::Dark),
                    other => Err(E::custom(format!("Unknown Theme string: {other}"))),
                }
            }
        }

        deserializer.deserialize_any(ThemeVisitor)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentColor {
    #[default]
    RustOrange,
    OceanBlue,
    Emerald,
    Violet,
    Rose,
}

impl AccentColor {
    pub const ALL: [AccentColor; 5] = [
        AccentColor::RustOrange,
        AccentColor::OceanBlue,
        AccentColor::Emerald,
        AccentColor::Violet,
        AccentColor::Rose,
    ];

    pub fn is_default(&self) -> bool {
        matches!(self, AccentColor::RustOrange)
    }

    pub fn display_name(self) -> &'static str {
        match self {
            AccentColor::RustOrange => "Rust Orange",
            AccentColor::OceanBlue => "Ocean Blue",
            AccentColor::Emerald => "Emerald",
            AccentColor::Violet => "Violet",
            AccentColor::Rose => "Rose",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BootstrapperIcon {
    IconBloxstrap = 0,
    Icon2008 = 1,
    Icon2011 = 2,
    IconEarly2015 = 3,
    IconLate2015 = 4,
    Icon2017 = 5,
    Icon2019 = 6,
    Icon2022 = 7,
    IconCustom = 8,
    #[default]
    IconRustrap = 9,
}

impl BootstrapperIcon {
    pub const ALL_DISPLAY_ORDER: [BootstrapperIcon; 10] = [
        BootstrapperIcon::IconRustrap,
        BootstrapperIcon::IconBloxstrap,
        BootstrapperIcon::Icon2022,
        BootstrapperIcon::Icon2019,
        BootstrapperIcon::Icon2017,
        BootstrapperIcon::IconLate2015,
        BootstrapperIcon::IconEarly2015,
        BootstrapperIcon::Icon2011,
        BootstrapperIcon::Icon2008,
        BootstrapperIcon::IconCustom,
    ];

    pub fn as_int(self) -> u64 {
        self as u64
    }

    pub fn label(self) -> &'static str {
        match self {
            BootstrapperIcon::IconRustrap => "Rustrap",
            BootstrapperIcon::IconBloxstrap => "Corestrap",
            BootstrapperIcon::Icon2008 => "2008",
            BootstrapperIcon::Icon2011 => "2011",
            BootstrapperIcon::IconEarly2015 => "Early 2015",
            BootstrapperIcon::IconLate2015 => "Late 2015",
            BootstrapperIcon::Icon2017 => "2017",
            BootstrapperIcon::Icon2019 => "2019",
            BootstrapperIcon::Icon2022 => "2022",
            BootstrapperIcon::IconCustom => "Custom",
        }
    }
}

impl Serialize for BootstrapperIcon {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.as_int())
    }
}

impl<'de> Deserialize<'de> for BootstrapperIcon {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct IconVisitor;

        impl<'de> de::Visitor<'de> for IconVisitor {
            type Value = BootstrapperIcon;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("BootstrapperIcon integer (0..=9) or enum string name")
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<BootstrapperIcon, E> {
                match value {
                    0 => Ok(BootstrapperIcon::IconBloxstrap),
                    1 => Ok(BootstrapperIcon::Icon2008),
                    2 => Ok(BootstrapperIcon::Icon2011),
                    3 => Ok(BootstrapperIcon::IconEarly2015),
                    4 => Ok(BootstrapperIcon::IconLate2015),
                    5 => Ok(BootstrapperIcon::Icon2017),
                    6 => Ok(BootstrapperIcon::Icon2019),
                    7 => Ok(BootstrapperIcon::Icon2022),
                    8 => Ok(BootstrapperIcon::IconCustom),
                    9 => Ok(BootstrapperIcon::IconRustrap),
                    other => Err(E::custom(format!("Unknown BootstrapperIcon integer: {other}"))),
                }
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<BootstrapperIcon, E> {
                if value < 0 {
                    return Err(E::custom(format!(
                        "Negative BootstrapperIcon integer: {value}"
                    )));
                }
                self.visit_u64(value as u64)
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<BootstrapperIcon, E> {
                match value.trim().to_ascii_lowercase().as_str() {
                    "iconbloxstrap" | "bloxstrap" | "corestrap" | "0" => {
                        Ok(BootstrapperIcon::IconBloxstrap)
                    }
                    "icon2008" | "2008" | "1" => Ok(BootstrapperIcon::Icon2008),
                    "icon2011" | "2011" | "2" => Ok(BootstrapperIcon::Icon2011),
                    "iconearly2015" | "early2015" | "3" => Ok(BootstrapperIcon::IconEarly2015),
                    "iconlate2015" | "late2015" | "4" => Ok(BootstrapperIcon::IconLate2015),
                    "icon2017" | "2017" | "5" => Ok(BootstrapperIcon::Icon2017),
                    "icon2019" | "2019" | "6" => Ok(BootstrapperIcon::Icon2019),
                    "icon2022" | "2022" | "7" => Ok(BootstrapperIcon::Icon2022),
                    "iconcustom" | "custom" | "8" => Ok(BootstrapperIcon::IconCustom),
                    "iconrustrap" | "rustrap" | "9" => Ok(BootstrapperIcon::IconRustrap),
                    other => Err(E::custom(format!("Unknown BootstrapperIcon string: {other}"))),
                }
            }
        }

        deserializer.deserialize_any(IconVisitor)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CustomIntegration {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub launch_args: String,
    #[serde(default = "default_true")]
    pub auto_close: bool,
}

impl Default for CustomIntegration {
    fn default() -> Self {
        Self {
            name: String::new(),
            location: String::new(),
            launch_args: String::new(),
            auto_close: true,
        }
    }
}

fn default_locale() -> String {
    "nil".to_string()
}

fn default_title() -> String {
    "Rustrap".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppSettings {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default = "default_true")]
    pub check_for_updates: bool,
    #[serde(default)]
    pub confirm_launches: bool,
    #[serde(default)]
    pub background_updates_enabled: bool,
    #[serde(default = "default_true")]
    pub use_fast_flag_manager: bool,
    #[serde(default = "default_true")]
    pub enable_activity_tracking: bool,
    #[serde(default = "default_true")]
    pub use_discord_rich_presence: bool,
    #[serde(rename = "HideRPCButtons", default = "default_true")]
    pub hide_rpc_buttons: bool,
    #[serde(default)]
    pub show_account_on_rich_presence: bool,
    #[serde(default)]
    pub show_server_details: bool,
    #[serde(default)]
    pub use_disable_app_patch: bool,
    #[serde(default)]
    pub custom_integrations: Vec<CustomIntegration>,
    #[serde(default)]
    pub bootstrapper_icon: BootstrapperIcon,
    #[serde(default = "default_title")]
    pub bootstrapper_title: String,
    #[serde(default)]
    pub bootstrapper_icon_custom_location: String,
    #[serde(default, skip_serializing_if = "AccentColor::is_default")]
    pub rust_accent: AccentColor,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            locale: default_locale(),
            check_for_updates: true,
            confirm_launches: false,
            background_updates_enabled: false,
            use_fast_flag_manager: true,
            enable_activity_tracking: true,
            use_discord_rich_presence: true,
            hide_rpc_buttons: true,
            show_account_on_rich_presence: false,
            show_server_details: false,
            use_disable_app_patch: false,
            custom_integrations: Vec::new(),
            bootstrapper_icon: BootstrapperIcon::IconRustrap,
            bootstrapper_title: default_title(),
            bootstrapper_icon_custom_location: String::new(),
            rust_accent: AccentColor::RustOrange,
            extra: Map::new(),
        }
    }
}

impl AppSettings {
    pub fn load(path: &Path) -> (Self, Option<String>) {
        load_json_atomic(path, "Settings.json")
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        save_json_atomic(self, path, "Settings.json")
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppState {
    #[serde(default)]
    pub force_reinstall: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AppState {
    pub fn load(path: &Path) -> (Self, Option<String>) {
        load_json_atomic(path, "State.json")
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        save_json_atomic(self, path, "State.json")
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct DistributionState {
    #[serde(default)]
    pub version_guid: String,
    #[serde(default)]
    pub package_hashes: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub mod_manifest: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl DistributionState {
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("DistributionState.json");
        load_json_atomic(path, label)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("DistributionState.json");
        save_json_atomic(self, path, label)
    }
}

fn load_json_atomic<T>(path: &Path, label: &str) -> (T, Option<String>)
where
    T: Default + for<'de> Deserialize<'de>,
{
    if !path.exists() {
        return (T::default(), None);
    }

    let raw = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            return (T::default(), Some(format!("Failed to read {label}: {err}")));
        }
    };

    match serde_json::from_str::<T>(&raw) {
        Ok(value) => (value, None),
        Err(err) => {
            let backup_path = format!("{}.bak", path.to_string_lossy());
            let _ = fs::copy(path, &backup_path);
            (
                T::default(),
                Some(format!(
                    "{label} was invalid ({err}). Backed up to {backup_path} and loaded defaults."
                )),
            )
        }
    }
}

fn save_json_atomic<T: Serialize>(value: &T, path: &Path, label: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory for {label}: {e}"))?;
        }
    }

    let payload = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Failed to serialize {label}: {e}"))?;

    let tmp_path = path.with_extension("json.tmp");
    let atomic_res = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(payload.as_bytes())?;
        file.flush()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if atomic_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
        fs::write(path, payload.as_bytes())
            .map_err(|e| format!("Failed to write {label}: {e}"))?;
    }

    Ok(())
}

/// Formats the current UTC timestamp as `YYYYMMDDTHHMMSSZ` using Howard Hinnant's civil-from-days algorithm.
pub fn utc_timestamp_compact() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format_unix_utc_compact(secs)
}

pub fn format_unix_utc_compact(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };

    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}
