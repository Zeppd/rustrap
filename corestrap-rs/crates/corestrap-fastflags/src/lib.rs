use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;

use md5::{Digest, Md5};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub const PRESET_FLAGS: &[(&str, &str)] = &[
    ("Rendering.ManualFullscreen", "FFlagHandleAltEnterFullscreenManually"),
    ("Rendering.DisableScaling", "DFFlagDisableDPIScale"),
    ("Rendering.MSAA", "FIntDebugForceMSAASamples"),
    ("Rendering.TextureQuality.OverrideEnabled", "DFFlagTextureQualityOverrideEnabled"),
    ("Rendering.TextureQuality.Level", "DFIntTextureQualityOverride"),
    ("Rendering.Mode.D3D11", "FFlagDebugGraphicsPreferD3D11"),
    ("Rendering.Mode.Vulkan", "FFlagDebugGraphicsPreferVulkan"),
    ("Rendering.Mode.OpenGL", "FFlagDebugGraphicsPreferOpenGL"),
    ("Rendering.FRMQualityOverride", "DFIntDebugFRMQualityLevelOverride"),
    ("Rendering.PauseVoxelizer", "DFFlagDebugPauseVoxelizer"),
    ("Rendering.GraySky", "FFlagDebugSkyGray"),
    ("Rendering.Grass.MaxDistance", "FIntFRMMaxGrassDistance"),
    ("Rendering.Grass.MinDistance", "FIntFRMMinGrassDistance"),
    ("Rendering.Grass.MotionFactor", "FIntGrassMovementReducedMotionFactor"),
    ("Rendering.CSG.Master", "DFIntCSGLevelOfDetailSwitchingDistance"),
    ("Rendering.CSG.L12", "DFIntCSGLevelOfDetailSwitchingDistanceL12"),
    ("Rendering.CSG.L23", "DFIntCSGLevelOfDetailSwitchingDistanceL23"),
    ("Rendering.CSG.L34", "DFIntCSGLevelOfDetailSwitchingDistanceL34"),
];

const VALID_PREFIXES: &[&str] = &[
    "FFlag", "DFFlag", "SFFlag", "FInt", "DFInt", "FString", "DFString", "FLog", "DFLog",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoadResult {
    pub existed: bool,
    pub hash: Option<String>,
    pub flags: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaveResult {
    pub hash: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FlagValidationResult {
    pub valid: bool,
    pub error_code: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Error)]
pub enum FastFlagError {
    #[error("Invalid JSON: {0}")]
    InvalidJson(String),
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Preset not found: {0}")]
    PresetNotFound(String),
}

impl FastFlagError {
    pub fn code(&self) -> &'static str {
        match self {
            FastFlagError::InvalidJson(_) => "invalid_json",
            FastFlagError::IoError(_) => "io_error",
            FastFlagError::PresetNotFound(_) => "preset_not_found",
        }
    }
}

fn md5_hex(data: &[u8]) -> String {
    let mut hasher = Md5::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

fn json_value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(if *b { "True".to_string() } else { "False".to_string() }),
        Value::Number(n) => Some(n.to_string()),
        other => Some(other.to_string()),
    }
}

fn parse_object_to_map(json_text: &str) -> Result<BTreeMap<String, String>, FastFlagError> {
    let value: Value = serde_json::from_str(json_text)
        .map_err(|e| FastFlagError::InvalidJson(e.to_string()))?;

    let obj = value
        .as_object()
        .ok_or_else(|| FastFlagError::InvalidJson("Root JSON value must be an object".into()))?;

    let mut map = BTreeMap::new();
    for (k, v) in obj {
        if let Some(s) = json_value_to_string(v) {
            map.insert(k.clone(), s);
        }
    }
    Ok(map)
}

#[derive(Debug, Default)]
pub struct FastFlagStore {
    props: BTreeMap<String, String>,
    original_props: BTreeMap<String, String>,
}

impl FastFlagStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load(&mut self, path: &Path, create_backup: bool) -> Result<LoadResult, FastFlagError> {
        if !path.exists() {
            self.props.clear();
            self.original_props.clear();
            if self.get_preset("Rendering.ManualFullscreen").is_none() {
                self.set_preset("Rendering.ManualFullscreen", Some("False".to_string()));
            }
            return Ok(LoadResult {
                existed: false,
                hash: None,
                flags: self.props.clone(),
            });
        }

        let contents = fs::read_to_string(path)
            .map_err(|e| FastFlagError::IoError(e.to_string()))?;

        let parsed = match parse_object_to_map(&contents) {
            Ok(map) => map,
            Err(err) => {
                if create_backup {
                    let backup_path = format!("{}.bak", path.to_string_lossy());
                    let _ = fs::copy(path, backup_path);
                }
                self.props.clear();
                self.original_props.clear();
                return Err(err);
            }
        };

        let hash = md5_hex(contents.as_bytes());
        self.props = parsed;
        self.original_props = self.props.clone();

        if self.get_preset("Rendering.ManualFullscreen").is_none() {
            self.set_preset("Rendering.ManualFullscreen", Some("False".to_string()));
        }

        Ok(LoadResult {
            existed: true,
            hash: Some(hash),
            flags: self.props.clone(),
        })
    }

    pub fn save(&mut self, path: &Path) -> Result<SaveResult, FastFlagError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| FastFlagError::IoError(e.to_string()))?;
            }
        }

        let json_out = serde_json::to_string_pretty(&self.props)
            .map_err(|e| FastFlagError::InvalidJson(e.to_string()))?;

        let tmp_path = path.with_extension("json.tmp");
        let write_atomic = (|| -> std::io::Result<()> {
            let mut f = fs::File::create(&tmp_path)?;
            f.write_all(json_out.as_bytes())?;
            f.flush()?;
            drop(f);
            fs::rename(&tmp_path, path)?;
            Ok(())
        })();

        if write_atomic.is_err() {
            let _ = fs::remove_file(&tmp_path);
            fs::write(path, json_out.as_bytes())
                .map_err(|e| FastFlagError::IoError(e.to_string()))?;
        }

        let hash = md5_hex(json_out.as_bytes());
        self.original_props = self.props.clone();

        Ok(SaveResult {
            hash,
            count: self.props.len(),
        })
    }

    pub fn set_value(&mut self, key: &str, value: Option<String>) {
        match value {
            None => {
                self.props.remove(key);
            }
            Some(v) => {
                if self.props.get(key).map(|s| s.as_str()) == Some(v.as_str()) {
                    return;
                }
                self.props.insert(key.to_string(), v);
            }
        }
    }

    pub fn get_value(&self, key: &str) -> Option<&str> {
        self.props.get(key).map(|s| s.as_str())
    }

    pub fn set_preset(&mut self, prefix: &str, value: Option<String>) {
        for (preset_key, flag_name) in PRESET_FLAGS {
            if preset_key.starts_with(prefix) {
                self.set_value(flag_name, value.clone());
            }
        }
    }

    pub fn set_preset_enum(&mut self, prefix: &str, target: &str, value: Option<String>) {
        let target_prefix = format!("{}.{}", prefix, target);
        for (preset_key, flag_name) in PRESET_FLAGS {
            if preset_key.starts_with(prefix) {
                if preset_key.starts_with(&target_prefix) {
                    self.set_value(flag_name, value.clone());
                } else {
                    self.set_value(flag_name, None);
                }
            }
        }
    }

    pub fn get_preset(&self, name: &str) -> Option<&str> {
        PRESET_FLAGS
            .iter()
            .find(|(k, _)| *k == name)
            .and_then(|(_, flag_name)| self.get_value(flag_name))
    }

    pub fn is_changed(&self) -> bool {
        self.original_props != self.props
    }

    pub fn get_all(&self) -> &BTreeMap<String, String> {
        &self.props
    }

    pub fn replace_all(&mut self, map: BTreeMap<String, String>) {
        self.props = map;
    }

    pub fn clear(&mut self) {
        self.props.clear();
    }
}

fn validate_filter(name: &str, value: &str) -> bool {
    static BOOL_RE: OnceLock<Regex> = OnceLock::new();
    static INT_RE: OnceLock<Regex> = OnceLock::new();
    static STR_RE: OnceLock<Regex> = OnceLock::new();

    if name.starts_with("FFlag") || name.starts_with("DFFlag") {
        let re = BOOL_RE.get_or_init(|| Regex::new(r"(?i)^(?:true|false)(;[\d]{1,})+$").unwrap());
        return re.is_match(value);
    }
    if name.starts_with("FInt") || name.starts_with("DFInt") {
        let re = INT_RE.get_or_init(|| Regex::new(r"^([\d]{1,})?(;[\d]{1,})+$").unwrap());
        return re.is_match(value);
    }
    if name.starts_with("FString")
        || name.starts_with("DFString")
        || name.starts_with("FLog")
        || name.starts_with("DFLog")
    {
        let re = STR_RE.get_or_init(|| Regex::new(r"^[^;]*(;[\d]{1,})+$").unwrap());
        return re.is_match(value);
    }
    false
}

pub fn validate_flag(name: &str, value: &str) -> FlagValidationResult {
    let err = |code: &str, msg: &str| FlagValidationResult {
        valid: false,
        error_code: Some(code.to_string()),
        error: Some(msg.to_string()),
    };

    if !VALID_PREFIXES.iter().any(|p| name.starts_with(p)) {
        return err("invalid_prefix", "Flag name has an invalid prefix");
    }

    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return err("invalid_character", "Flag name contains invalid characters");
    }

    if name.ends_with("_PlaceFilter") || name.ends_with("_DataCenterFilter") {
        if !validate_filter(name, value) {
            return err("invalid_place_filter", "Flag filter value is invalid");
        }
        return FlagValidationResult {
            valid: true,
            error_code: None,
            error: None,
        };
    }

    if (name.starts_with("FInt") || name.starts_with("DFInt")) && value.parse::<i32>().is_err() {
        return err("invalid_number", "Flag value must be a valid 32-bit integer");
    }

    if name.starts_with("FFlag") || name.starts_with("DFFlag") {
        let lower = value.to_ascii_lowercase();
        if lower != "true" && lower != "false" {
            return err("invalid_bool", "Flag value must be 'true' or 'false'");
        }
    }

    FlagValidationResult {
        valid: true,
        error_code: None,
        error: None,
    }
}

/// Strip `//` line comments and `/* ... */` block comments outside of JSON strings.
fn strip_json_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        if b == b'"' {
            in_string = true;
            out.push('"');
            i += 1;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

/// Remove trailing commas immediately preceding `}` or `]` outside of JSON strings.
fn strip_trailing_commas(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        let ch = input[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();

        if in_string {
            out.push(ch);
            i += ch_len;
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += 1;
        } else if ch == ',' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'}' || bytes[j] == b']') {
                i += 1;
                continue;
            }
            out.push(',');
            i += 1;
        } else {
            out.push(ch);
            i += ch_len;
        }
    }

    out
}

pub fn parse_import_json(raw: &str) -> Result<BTreeMap<String, String>, FastFlagError> {
    let mut json = raw.trim().to_string();

    if !json.starts_with('{') {
        json.insert(0, '{');
    }

    if !json.ends_with('}') {
        if let Some(last_idx) = json.rfind('}') {
            json.truncate(last_idx + 1);
        } else {
            json.push('}');
        }
    }

    let without_comments = strip_json_comments(&json);
    let cleaned = strip_trailing_commas(&without_comments);
    parse_object_to_map(&cleaned)
}
