use std::collections::BTreeMap;
use std::fs;

use corestrap_fastflags::{parse_import_json, validate_flag, FastFlagStore};

use crate::paths::AppPaths;

pub const BUILTIN_DEFAULT_ID: &str = "__default__";
pub const BUILTIN_PERFORMANCE_ID: &str = "__performance__";
pub const BUILTIN_BALANCED_ID: &str = "__balanced__";
pub const BUILTIN_HIGH_VISUAL_ID: &str = "__high_visual__";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderingMode {
    Default,
    D3D11,
    Vulkan,
    OpenGL,
}

impl RenderingMode {
    pub const ALL: [RenderingMode; 4] = [
        RenderingMode::Default,
        RenderingMode::D3D11,
        RenderingMode::Vulkan,
        RenderingMode::OpenGL,
    ];

    pub fn preset_target(self) -> &'static str {
        match self {
            RenderingMode::Default => "None",
            RenderingMode::D3D11 => "D3D11",
            RenderingMode::Vulkan => "Vulkan",
            RenderingMode::OpenGL => "OpenGL",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RenderingMode::Default => "Automatic",
            RenderingMode::D3D11 => "Direct3D 11",
            RenderingMode::Vulkan => "Vulkan",
            RenderingMode::OpenGL => "OpenGL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsaaMode {
    Default,
    X1,
    X2,
    X4,
    X8,
}

impl MsaaMode {
    pub const ALL: [MsaaMode; 5] = [
        MsaaMode::Default,
        MsaaMode::X1,
        MsaaMode::X2,
        MsaaMode::X4,
        MsaaMode::X8,
    ];

    pub fn value(self) -> Option<&'static str> {
        match self {
            MsaaMode::Default => None,
            MsaaMode::X1 => Some("1"),
            MsaaMode::X2 => Some("2"),
            MsaaMode::X4 => Some("4"),
            MsaaMode::X8 => Some("8"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MsaaMode::Default => "Automatic",
            MsaaMode::X1 => "1x",
            MsaaMode::X2 => "2x",
            MsaaMode::X4 => "4x",
            MsaaMode::X8 => "8x",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureQuality {
    Default,
    Level0,
    Level1,
    Level2,
    Level3,
}

impl TextureQuality {
    pub const ALL: [TextureQuality; 5] = [
        TextureQuality::Default,
        TextureQuality::Level0,
        TextureQuality::Level1,
        TextureQuality::Level2,
        TextureQuality::Level3,
    ];

    pub fn value(self) -> Option<&'static str> {
        match self {
            TextureQuality::Default => None,
            TextureQuality::Level0 => Some("0"),
            TextureQuality::Level1 => Some("1"),
            TextureQuality::Level2 => Some("2"),
            TextureQuality::Level3 => Some("3"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TextureQuality::Default => "Automatic",
            TextureQuality::Level0 => "Level 0 (Lowest)",
            TextureQuality::Level1 => "Level 1 (Low)",
            TextureQuality::Level2 => "Level 2 (Medium)",
            TextureQuality::Level3 => "Level 3 (High)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastFlagProfile {
    pub id: String,
    pub display_name: String,
    pub is_builtin: bool,
}

fn is_reserved_profile_name(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        BUILTIN_DEFAULT_ID,
        BUILTIN_PERFORMANCE_ID,
        BUILTIN_BALANCED_ID,
        BUILTIN_HIGH_VISUAL_ID,
        "Default (Reset Presets)",
        "Performance (Low-End FPS)",
        "Balanced (Medium)",
        "High Visual Quality",
        "Standar (Reset Preset)",
        "Performa (FPS Tinggi / Ringan)",
        "Seimbang (Menengah)",
        "Kualitas Visual Tinggi",
    ];
    RESERVED.iter().any(|r| r.eq_ignore_ascii_case(name))
}

fn is_valid_profile_filename(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    const FORBIDDEN: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    !name.chars().any(|c| FORBIDDEN.contains(&c) || c.is_control())
}

pub struct FastFlagsController {
    pub store: FastFlagStore,
    saved_props: BTreeMap<String, String>,
    pub profiles: Vec<FastFlagProfile>,
    pub selected_profile_id: String,
    pub new_profile_name: String,
    pre_reset_flags: Option<BTreeMap<String, String>>,
}

impl Default for FastFlagsController {
    fn default() -> Self {
        Self::new()
    }
}

impl FastFlagsController {
    pub fn new() -> Self {
        Self {
            store: FastFlagStore::new(),
            saved_props: BTreeMap::new(),
            profiles: Vec::new(),
            selected_profile_id: BUILTIN_DEFAULT_ID.to_string(),
            new_profile_name: String::new(),
            pre_reset_flags: None,
        }
    }

    pub fn load(&mut self, paths: &AppPaths) -> Option<String> {
        self.pre_reset_flags = None;
        let warning = match self.store.load(&paths.fastflags_file, true) {
            Ok(_) => None,
            Err(err) => {
                // Ensure safe ManualFullscreen default remains set on fresh store after backup
                self.store
                    .set_preset("Rendering.ManualFullscreen", Some("False".to_string()));
                Some(format!(
                    "ClientAppSettings.json was invalid ({err}). Backed up to .bak and loaded defaults."
                ))
            }
        };
        self.saved_props = self.store.get_all().clone();
        self.refresh_profiles(paths, None);
        warning
    }

    pub fn save(&mut self, paths: &AppPaths) -> Result<(), String> {
        self.store
            .save(&paths.fastflags_file)
            .map(|_| {
                self.saved_props = self.store.get_all().clone();
            })
            .map_err(|e| format!("Failed to save ClientAppSettings.json: {e}"))
    }

    pub fn is_dirty(&self) -> bool {
        self.store.get_all() != &self.saved_props
    }

    pub fn flag_count(&self) -> usize {
        self.store.get_all().len()
    }

    pub fn refresh_profiles(&mut self, paths: &AppPaths, select_id: Option<&str>) {
        let mut profiles = vec![
            FastFlagProfile {
                id: BUILTIN_DEFAULT_ID.to_string(),
                display_name: "Default (Reset Presets)".to_string(),
                is_builtin: true,
            },
            FastFlagProfile {
                id: BUILTIN_PERFORMANCE_ID.to_string(),
                display_name: "Performance (Low-End FPS)".to_string(),
                is_builtin: true,
            },
            FastFlagProfile {
                id: BUILTIN_BALANCED_ID.to_string(),
                display_name: "Balanced (Medium)".to_string(),
                is_builtin: true,
            },
            FastFlagProfile {
                id: BUILTIN_HIGH_VISUAL_ID.to_string(),
                display_name: "High Visual Quality".to_string(),
                is_builtin: true,
            },
        ];

        if let Ok(entries) = fs::read_dir(&paths.fastflag_profiles) {
            let mut custom_names: Vec<String> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|ext| ext.to_str())
                            .map(|ext| ext.eq_ignore_ascii_case("json"))
                            .unwrap_or(false)
                })
                .filter_map(|p| {
                    p.file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| s.trim().to_string())
                })
                .filter(|name| !name.is_empty() && !is_reserved_profile_name(name))
                .collect();

            custom_names.sort_by_key(|a| a.to_ascii_lowercase());
            for name in custom_names {
                profiles.push(FastFlagProfile {
                    id: name.clone(),
                    display_name: name,
                    is_builtin: false,
                });
            }
        }

        self.profiles = profiles;

        let target = select_id.unwrap_or(&self.selected_profile_id);
        if let Some(found) = self
            .profiles
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(target))
        {
            self.selected_profile_id = found.id.clone();
        } else {
            self.selected_profile_id = BUILTIN_DEFAULT_ID.to_string();
        }
    }

    pub fn can_delete_selected_profile(&self) -> bool {
        self.profiles
            .iter()
            .find(|p| p.id == self.selected_profile_id)
            .map(|p| !p.is_builtin)
            .unwrap_or(false)
    }

    pub fn clear_all_presets(&mut self) {
        self.store.set_preset("Rendering.MSAA", None);
        self.store.set_preset("Rendering.TextureQuality", None);
        self.store.set_preset("Rendering.DisableScaling", None);
        self.store.set_preset("Rendering.Mode", None);
        self.store.set_preset("Rendering.FRMQualityOverride", None);
        self.store.set_preset("Rendering.PauseVoxelizer", None);
        self.store.set_preset("Rendering.GraySky", None);
        self.store.set_preset("Rendering.Grass", None);
        self.store.set_preset("Rendering.CSG", None);
        self.store
            .set_preset("Rendering.ManualFullscreen", Some("False".to_string()));
    }

    pub fn apply_profile(&mut self, paths: &AppPaths, profile_id: &str) -> Result<String, String> {
        self.pre_reset_flags = None;
        match profile_id {
            BUILTIN_DEFAULT_ID => {
                self.clear_all_presets();
                Ok("Default (Reset Presets)".to_string())
            }
            BUILTIN_PERFORMANCE_ID => {
                self.clear_all_presets();
                self.store.set_preset("Rendering.MSAA", Some("1".into()));
                self.store
                    .set_preset("Rendering.TextureQuality.OverrideEnabled", Some("True".into()));
                self.store
                    .set_preset("Rendering.TextureQuality.Level", Some("0".into()));
                self.store
                    .set_preset("Rendering.Grass.MaxDistance", Some("0".into()));
                self.store
                    .set_preset("Rendering.Grass.MinDistance", Some("0".into()));
                self.store
                    .set_preset("Rendering.Grass.MotionFactor", Some("0".into()));
                self.store
                    .set_preset("Rendering.CSG.Master", Some("100".into()));
                self.store
                    .set_preset("Rendering.CSG.L12", Some("75".into()));
                self.store
                    .set_preset("Rendering.CSG.L23", Some("100".into()));
                self.store
                    .set_preset("Rendering.CSG.L34", Some("150".into()));
                Ok("Performance (Low-End FPS)".to_string())
            }
            BUILTIN_BALANCED_ID => {
                self.clear_all_presets();
                self.store.set_preset("Rendering.MSAA", Some("2".into()));
                self.store
                    .set_preset("Rendering.TextureQuality.OverrideEnabled", Some("True".into()));
                self.store
                    .set_preset("Rendering.TextureQuality.Level", Some("2".into()));
                self.store
                    .set_preset("Rendering.DisableScaling", Some("True".into()));
                self.store
                    .set_preset("Rendering.Grass.MaxDistance", Some("300".into()));
                self.store
                    .set_preset("Rendering.Grass.MinDistance", Some("100".into()));
                self.store
                    .set_preset("Rendering.Grass.MotionFactor", Some("50".into()));
                self.store
                    .set_preset("Rendering.CSG.Master", Some("2000".into()));
                self.store
                    .set_preset("Rendering.CSG.L12", Some("1000".into()));
                self.store
                    .set_preset("Rendering.CSG.L23", Some("1500".into()));
                self.store
                    .set_preset("Rendering.CSG.L34", Some("2500".into()));
                Ok("Balanced (Medium)".to_string())
            }
            BUILTIN_HIGH_VISUAL_ID => {
                self.clear_all_presets();
                self.store.set_preset("Rendering.MSAA", Some("4".into()));
                self.store
                    .set_preset("Rendering.TextureQuality.OverrideEnabled", Some("True".into()));
                self.store
                    .set_preset("Rendering.TextureQuality.Level", Some("3".into()));
                self.store
                    .set_preset("Rendering.DisableScaling", Some("True".into()));
                self.store
                    .set_preset("Rendering.CSG.Master", Some("10000".into()));
                self.store
                    .set_preset("Rendering.CSG.L34", Some("10000".into()));
                Ok("High Visual Quality".to_string())
            }
            custom_id => {
                if !is_valid_profile_filename(custom_id) {
                    return Err(format!("Invalid profile name: '{custom_id}'"));
                }
                let profile_path = paths.fastflag_profiles.join(format!("{custom_id}.json"));
                if !profile_path.is_file() {
                    self.refresh_profiles(paths, Some(BUILTIN_DEFAULT_ID));
                    return Err(format!("Profile '{custom_id}' was not found."));
                }
                let raw = fs::read_to_string(&profile_path)
                    .map_err(|e| format!("Failed to read profile '{custom_id}': {e}"))?;
                let parsed = parse_import_json(&raw)
                    .map_err(|e| format!("Invalid profile JSON '{custom_id}': {e}"))?;
                self.store.replace_all(parsed);
                Ok(custom_id.to_string())
            }
        }
    }

    pub fn save_custom_profile(
        &mut self,
        paths: &AppPaths,
        raw_name: &str,
    ) -> Result<usize, String> {
        let name = raw_name.trim();
        if !is_valid_profile_filename(name) {
            return Err("Invalid profile name (avoid empty, '.', '..', or /\\:*?\"<>|).".into());
        }
        if is_reserved_profile_name(name) {
            return Err(format!("'{name}' is a reserved built-in profile name."));
        }

        fs::create_dir_all(&paths.fastflag_profiles)
            .map_err(|e| format!("Failed to create FastFlagProfiles directory: {e}"))?;

        let all = self.store.get_all();
        let count = all.len();
        let json = serde_json::to_string_pretty(all)
            .map_err(|e| format!("Failed to serialize profile: {e}"))?;
        let profile_path = paths.fastflag_profiles.join(format!("{name}.json"));
        fs::write(&profile_path, json.as_bytes())
            .map_err(|e| format!("Failed to write profile '{name}': {e}"))?;

        self.new_profile_name.clear();
        self.refresh_profiles(paths, Some(name));
        Ok(count)
    }

    pub fn delete_custom_profile(
        &mut self,
        paths: &AppPaths,
        profile_id: &str,
    ) -> Result<(), String> {
        if is_reserved_profile_name(profile_id) {
            return Err("Built-in profiles cannot be deleted.".into());
        }
        if !is_valid_profile_filename(profile_id) {
            return Err("Invalid profile name.".into());
        }
        let path = paths.fastflag_profiles.join(format!("{profile_id}.json"));
        if path.is_file() {
            fs::remove_file(&path)
                .map_err(|e| format!("Failed to delete profile '{profile_id}': {e}"))?;
        }
        self.refresh_profiles(paths, Some(BUILTIN_DEFAULT_ID));
        Ok(())
    }

    pub fn is_reset_active(&self) -> bool {
        self.pre_reset_flags.is_some()
    }

    pub fn set_reset_configuration(&mut self, enable: bool) {
        if enable && self.pre_reset_flags.is_none() {
            self.pre_reset_flags = Some(self.store.get_all().clone());
            self.store.clear();
        } else if !enable {
            if let Some(prev) = self.pre_reset_flags.take() {
                self.store.replace_all(prev);
            }
        }
    }

    // ---- 18 allowlisted preset accessors matching FastFlagsViewModel.cs 1:1 ----

    pub fn rendering_mode(&self) -> RenderingMode {
        for mode in [
            RenderingMode::D3D11,
            RenderingMode::Vulkan,
            RenderingMode::OpenGL,
        ] {
            let key = format!("Rendering.Mode.{}", mode.preset_target());
            if self
                .store
                .get_preset(&key)
                .map(|v| v.eq_ignore_ascii_case("true"))
                .unwrap_or(false)
            {
                return mode;
            }
        }
        RenderingMode::Default
    }

    pub fn set_rendering_mode(&mut self, mode: RenderingMode) {
        let value = if mode == RenderingMode::Default {
            None
        } else {
            Some("True".to_string())
        };
        self.store
            .set_preset_enum("Rendering.Mode", mode.preset_target(), value);
    }

    pub fn msaa_mode(&self) -> MsaaMode {
        match self.store.get_preset("Rendering.MSAA") {
            Some("1") => MsaaMode::X1,
            Some("2") => MsaaMode::X2,
            Some("4") => MsaaMode::X4,
            Some("8") => MsaaMode::X8,
            _ => MsaaMode::Default,
        }
    }

    pub fn set_msaa_mode(&mut self, mode: MsaaMode) {
        self.store
            .set_preset("Rendering.MSAA", mode.value().map(str::to_string));
    }

    pub fn texture_quality(&self) -> TextureQuality {
        match self.store.get_preset("Rendering.TextureQuality.Level") {
            Some("0") => TextureQuality::Level0,
            Some("1") => TextureQuality::Level1,
            Some("2") => TextureQuality::Level2,
            Some("3") => TextureQuality::Level3,
            _ => TextureQuality::Default,
        }
    }

    pub fn set_texture_quality(&mut self, quality: TextureQuality) {
        if quality == TextureQuality::Default {
            self.store.set_preset("Rendering.TextureQuality", None);
        } else {
            self.store
                .set_preset("Rendering.TextureQuality.OverrideEnabled", Some("True".into()));
            self.store.set_preset(
                "Rendering.TextureQuality.Level",
                quality.value().map(str::to_string),
            );
        }
    }

    pub fn fix_display_scaling(&self) -> bool {
        self.store
            .get_preset("Rendering.DisableScaling")
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    }

    pub fn set_fix_display_scaling(&mut self, enabled: bool) {
        self.store.set_preset(
            "Rendering.DisableScaling",
            if enabled { Some("True".into()) } else { None },
        );
    }

    // ExclusiveFullscreen is inverted relative to FFlagHandleAltEnterFullscreenManually
    pub fn exclusive_fullscreen(&self) -> bool {
        !self
            .store
            .get_preset("Rendering.ManualFullscreen")
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    }

    pub fn set_exclusive_fullscreen(&mut self, enabled: bool) {
        self.store.set_preset(
            "Rendering.ManualFullscreen",
            Some(if enabled { "False" } else { "True" }.into()),
        );
    }

    pub fn pause_voxelizer(&self) -> bool {
        self.store
            .get_preset("Rendering.PauseVoxelizer")
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    }

    pub fn set_pause_voxelizer(&mut self, enabled: bool) {
        self.store.set_preset(
            "Rendering.PauseVoxelizer",
            if enabled { Some("True".into()) } else { None },
        );
    }

    pub fn gray_sky(&self) -> bool {
        self.store
            .get_preset("Rendering.GraySky")
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    }

    pub fn set_gray_sky(&mut self, enabled: bool) {
        self.store.set_preset(
            "Rendering.GraySky",
            if enabled { Some("True".into()) } else { None },
        );
    }

    pub fn is_preset_set(&self, preset_key: &str) -> bool {
        self.store
            .get_preset(preset_key)
            .map(|v| !v.is_empty())
            .unwrap_or(false)
    }

    pub fn get_int_preset(&self, preset_key: &str, min: i32, max: i32, fallback: i32) -> i32 {
        self.store
            .get_preset(preset_key)
            .and_then(|v| v.parse::<i32>().ok())
            .map(|n| n.clamp(min, max))
            .unwrap_or(fallback)
    }

    pub fn reset_preset(&mut self, preset_key: &str) {
        self.store.set_preset(preset_key, None);
    }

    pub fn frm_quality(&self) -> i32 {
        self.get_int_preset("Rendering.FRMQualityOverride", 0, 21, 0)
    }

    pub fn set_frm_quality(&mut self, value: i32) {
        let clamped = value.clamp(0, 21);
        self.store.set_preset(
            "Rendering.FRMQualityOverride",
            if clamped == 0 {
                None
            } else {
                Some(clamped.to_string())
            },
        );
    }

    pub fn max_grass_distance(&self) -> i32 {
        self.get_int_preset("Rendering.Grass.MaxDistance", 0, 1000, 1000)
    }

    pub fn set_max_grass_distance(&mut self, value: i32) {
        let clamped = value.clamp(0, 1000);
        self.store
            .set_preset("Rendering.Grass.MaxDistance", Some(clamped.to_string()));
        if self.is_preset_set("Rendering.Grass.MinDistance") && self.min_grass_distance() > clamped {
            self.store
                .set_preset("Rendering.Grass.MinDistance", Some(clamped.to_string()));
        }
    }

    pub fn min_grass_distance(&self) -> i32 {
        self.get_int_preset("Rendering.Grass.MinDistance", 0, 1000, 100)
    }

    pub fn set_min_grass_distance(&mut self, value: i32) {
        let clamped = value.clamp(0, 1000);
        self.store
            .set_preset("Rendering.Grass.MinDistance", Some(clamped.to_string()));
        if self.is_preset_set("Rendering.Grass.MaxDistance") && self.max_grass_distance() < clamped {
            self.store
                .set_preset("Rendering.Grass.MaxDistance", Some(clamped.to_string()));
        }
    }

    pub fn grass_motion_factor(&self) -> i32 {
        self.get_int_preset("Rendering.Grass.MotionFactor", 0, 100, 100)
    }

    pub fn set_grass_motion_factor(&mut self, value: i32) {
        let clamped = value.clamp(0, 100);
        self.store
            .set_preset("Rendering.Grass.MotionFactor", Some(clamped.to_string()));
    }

    pub fn csg_distance(&self, preset_key: &str) -> i32 {
        self.get_int_preset(preset_key, 0, 10000, 2000)
    }

    pub fn set_csg_distance(&mut self, preset_key: &str, value: i32) {
        let clamped = value.clamp(0, 10000);
        self.store.set_preset(preset_key, Some(clamped.to_string()));
    }

    // ---- FastFlag Editor operations ----

    pub fn add_single_flag(&mut self, raw_name: &str, raw_value: &str) -> Result<(), String> {
        let name = raw_name.trim();
        let value = raw_value.trim();
        if self.store.get_value(name).is_some() {
            return Err(format!("Flag '{name}' already exists."));
        }
        let check = validate_flag(name, value);
        if !check.valid {
            return Err(check
                .error
                .unwrap_or_else(|| format!("Invalid flag '{name}'")));
        }
        self.store.set_value(name, Some(value.to_string()));
        Ok(())
    }

    pub fn update_flag_value(&mut self, name: &str, raw_value: &str) -> Result<(), String> {
        let value = raw_value.trim();
        let check = validate_flag(name, value);
        if !check.valid {
            return Err(check
                .error
                .unwrap_or_else(|| format!("Invalid value for '{name}'")));
        }
        self.store.set_value(name, Some(value.to_string()));
        Ok(())
    }

    pub fn delete_flag(&mut self, name: &str) {
        self.store.set_value(name, None);
    }

    /// Returns `(added_or_updated_count, skipped_existing_count, invalid_entries)`.
    pub fn import_json(
        &mut self,
        raw: &str,
        overwrite_existing: bool,
    ) -> Result<(usize, usize, Vec<String>), String> {
        let parsed = parse_import_json(raw).map_err(|e| format!("Invalid JSON: {e}"))?;
        let mut applied = 0usize;
        let mut skipped = 0usize;
        let mut invalid = Vec::new();

        for (k, v) in parsed {
            if self.store.get_value(&k).is_some() && !overwrite_existing {
                skipped += 1;
                continue;
            }
            let check = validate_flag(&k, &v);
            if !check.valid {
                invalid.push(format!(
                    "{k}: {}",
                    check.error.unwrap_or_else(|| "invalid".into())
                ));
                continue;
            }
            self.store.set_value(&k, Some(v));
            applied += 1;
        }

        Ok((applied, skipped, invalid))
    }

    pub fn export_json(&self) -> String {
        serde_json::to_string_pretty(self.store.get_all()).unwrap_or_else(|_| "{}".to_string())
    }
}
