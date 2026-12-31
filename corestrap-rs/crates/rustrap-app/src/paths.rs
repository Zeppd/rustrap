use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const PLAYER_EXE_NAME: &str = "RobloxPlayerBeta.exe";
pub const STUDIO_EXE_NAME: &str = "RobloxStudioBeta.exe";

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub base: PathBuf,
    pub downloads: PathBuf,
    pub logs: PathBuf,
    pub versions: PathBuf,
    pub modifications: PathBuf,
    pub fastflag_profiles: PathBuf,
    pub settings_file: PathBuf,
    pub state_file: PathBuf,
    pub fastflags_file: PathBuf,
    pub temp: PathBuf,
    pub temp_updates: PathBuf,
    pub temp_logs: PathBuf,
}

impl AppPaths {
    pub fn from_base(base: PathBuf, temp_root: PathBuf) -> Self {
        let downloads = base.join("Downloads");
        let logs = base.join("Logs");
        let versions = base.join("Versions");
        let modifications = base.join("Modifications");
        let fastflag_profiles = base.join("FastFlagProfiles");
        let settings_file = base.join("Settings.json");
        let state_file = base.join("State.json");
        let fastflags_file = modifications
            .join("ClientSettings")
            .join("ClientAppSettings.json");
        let temp_updates = temp_root.join("Updates");
        let temp_logs = temp_root.join("Logs");

        Self {
            base,
            downloads,
            logs,
            versions,
            modifications,
            fastflag_profiles,
            settings_file,
            state_file,
            fastflags_file,
            temp: temp_root,
            temp_updates,
            temp_logs,
        }
    }

    pub fn discover() -> Self {
        let base = if let Some(override_dir) = std::env::var_os("RUSTRAP_BASE_DIR") {
            PathBuf::from(override_dir)
        } else {
            default_base_dir()
        };

        let temp_root = std::env::temp_dir().join("Rustrap");
        Self::from_base(base, temp_root)
    }

    pub fn ensure_base_dirs(&self) -> std::io::Result<()> {
        fs::create_dir_all(&self.base)?;
        fs::create_dir_all(&self.logs)?;
        fs::create_dir_all(&self.modifications)?;
        fs::create_dir_all(&self.temp_updates)?;
        Ok(())
    }

    pub fn detect_roblox_binary(&self, exe_name: &str) -> Option<PathBuf> {
        #[cfg(windows)]
        let roots = {
            let mut v = vec![self.versions.clone()];
            if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
                v.push(PathBuf::from(local_app_data).join("Roblox").join("Versions"));
            }
            v
        };

        #[cfg(not(windows))]
        let roots = vec![self.versions.clone()];

        let mut best: Option<(SystemTime, PathBuf)> = None;
        for root in roots {
            if let Some(found) = find_newest_exe_in_dir(&root, exe_name) {
                match &best {
                    None => best = Some(found),
                    Some((best_time, _)) if found.0 > *best_time => best = Some(found),
                    _ => {}
                }
            }
        }

        best.map(|(_, path)| path)
    }

    pub fn detect_installed_roblox_player(&self) -> Option<PathBuf> {
        self.detect_roblox_binary(PLAYER_EXE_NAME)
    }

    pub fn detect_installed_roblox_studio(&self) -> Option<PathBuf> {
        self.detect_roblox_binary(STUDIO_EXE_NAME)
    }

    pub fn custom_font_file(&self) -> PathBuf {
        self.modifications
            .join("content")
            .join("fonts")
            .join("CustomFont.ttf")
    }

    pub fn emoji_font_file(&self) -> PathBuf {
        self.modifications
            .join("content")
            .join("fonts")
            .join("TwemojiMozilla.ttf")
    }

    pub fn icons_dir(&self) -> PathBuf {
        self.base.join("Icons")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.base.join("Backups")
    }

    pub fn player_state_file(&self) -> PathBuf {
        self.base.join("PlayerState.json")
    }

    pub fn studio_state_file(&self) -> PathBuf {
        self.base.join("StudioState.json")
    }

    pub fn roblox_downloads_cache(&self) -> Option<PathBuf> {
        #[cfg(windows)]
        {
            std::env::var_os("LOCALAPPDATA")
                .map(|d| PathBuf::from(d).join("Roblox").join("Downloads"))
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

fn find_newest_exe_in_dir(versions_dir: &Path, exe_name: &str) -> Option<(SystemTime, PathBuf)> {
    let entries = fs::read_dir(versions_dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;

    for entry in entries.flatten() {
        let dir_path = entry.path();
        if !dir_path.is_dir() {
            continue;
        }
        let candidate = dir_path.join(exe_name);
        if candidate.is_file() {
            let modified = fs::metadata(&candidate)
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            match &best {
                None => best = Some((modified, candidate)),
                Some((best_time, _)) if modified > *best_time => best = Some((modified, candidate)),
                _ => {}
            }
        }
    }

    best
}

fn default_base_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local_app_data).join("Rustrap");
        }
    }

    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("Rustrap");
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("Rustrap");
        }
    }

    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("Rustrap")
}
