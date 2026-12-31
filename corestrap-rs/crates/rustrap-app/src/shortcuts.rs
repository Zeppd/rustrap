use std::fs;

use crate::assets::EMBEDDED_ICONS;
use crate::paths::AppPaths;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutsState {
    pub extract_icons: bool,
    pub original_extract_icons: bool,
    pub desktop_app: bool,
    pub original_desktop_app: bool,
    pub start_menu_app: bool,
    pub original_start_menu_app: bool,
    pub desktop_player: bool,
    pub original_desktop_player: bool,
    pub desktop_studio: bool,
    pub original_desktop_studio: bool,
    pub desktop_settings: bool,
    pub original_desktop_settings: bool,
}

impl Default for ShortcutsState {
    fn default() -> Self {
        Self {
            extract_icons: false,
            original_extract_icons: false,
            desktop_app: false,
            original_desktop_app: false,
            desktop_player: false,
            original_desktop_player: false,
            desktop_studio: false,
            original_desktop_studio: false,
            desktop_settings: false,
            original_desktop_settings: false,
            start_menu_app: false,
            original_start_menu_app: false,
        }
    }
}

impl ShortcutsState {
    pub fn detect(paths: &AppPaths) -> Self {
        let extract_icons = paths.icons_dir().is_dir();

        #[cfg(windows)]
        let (desktop_app, start_menu_app, desktop_player, desktop_studio, desktop_settings) = {
            let desktop = windows_desktop_dir();
            let start_menu = windows_start_menu_dir();
            (
                desktop
                    .as_ref()
                    .map(|d| d.join("Rustrap.lnk").is_file())
                    .unwrap_or(false),
                start_menu
                    .as_ref()
                    .map(|d| d.join("Rustrap.lnk").is_file())
                    .unwrap_or(false),
                desktop
                    .as_ref()
                    .map(|d| d.join("Launch Roblox.lnk").is_file())
                    .unwrap_or(false),
                desktop
                    .as_ref()
                    .map(|d| d.join("Launch Roblox Studio.lnk").is_file())
                    .unwrap_or(false),
                desktop
                    .as_ref()
                    .map(|d| d.join("Rustrap Settings.lnk").is_file())
                    .unwrap_or(false),
            )
        };

        #[cfg(not(windows))]
        let (desktop_app, start_menu_app, desktop_player, desktop_studio, desktop_settings) =
            (false, false, false, false, false);

        Self {
            extract_icons,
            original_extract_icons: extract_icons,
            desktop_app,
            original_desktop_app: desktop_app,
            start_menu_app,
            original_start_menu_app: start_menu_app,
            desktop_player,
            original_desktop_player: desktop_player,
            desktop_studio,
            original_desktop_studio: desktop_studio,
            desktop_settings,
            original_desktop_settings: desktop_settings,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.extract_icons != self.original_extract_icons
            || self.desktop_app != self.original_desktop_app
            || self.start_menu_app != self.original_start_menu_app
            || self.desktop_player != self.original_desktop_player
            || self.desktop_studio != self.original_desktop_studio
            || self.desktop_settings != self.original_desktop_settings
    }

    pub fn apply(&mut self, paths: &AppPaths) -> Result<(), String> {
        if self.extract_icons != self.original_extract_icons {
            let dir = paths.icons_dir();
            if self.extract_icons {
                fs::create_dir_all(&dir)
                    .map_err(|e| format!("Failed to create Icons directory: {e}"))?;
                for (name, bytes) in EMBEDDED_ICONS {
                    let target = dir.join(name);
                    fs::write(&target, bytes)
                        .map_err(|e| format!("Failed to write icon '{name}': {e}"))?;
                }
            } else if dir.is_dir() {
                fs::remove_dir_all(&dir)
                    .map_err(|e| format!("Failed to remove Icons directory: {e}"))?;
            }
            self.original_extract_icons = self.extract_icons;
        }

        #[cfg(windows)]
        {
            self.apply_windows_shortcuts()?;
        }

        self.original_desktop_app = self.desktop_app;
        self.original_start_menu_app = self.start_menu_app;
        self.original_desktop_player = self.desktop_player;
        self.original_desktop_studio = self.desktop_studio;
        self.original_desktop_settings = self.desktop_settings;
        Ok(())
    }

    #[cfg(windows)]
    fn apply_windows_shortcuts(&self) -> Result<(), String> {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Failed to resolve executable path: {e}"))?;
        let target = exe_path.to_string_lossy().into_owned();

        if let Some(desktop) = windows_desktop_dir() {
            let entries = [
                (
                    self.desktop_app,
                    self.original_desktop_app,
                    desktop.join("Rustrap.lnk"),
                    "",
                ),
                (
                    self.desktop_player,
                    self.original_desktop_player,
                    desktop.join("Launch Roblox.lnk"),
                    "-player",
                ),
                (
                    self.desktop_studio,
                    self.original_desktop_studio,
                    desktop.join("Launch Roblox Studio.lnk"),
                    "-studio",
                ),
                (
                    self.desktop_settings,
                    self.original_desktop_settings,
                    desktop.join("Rustrap Settings.lnk"),
                    "-settings",
                ),
            ];

            for (enabled, original, lnk_path, args) in entries {
                if enabled != original {
                    sync_shortcut(&lnk_path, &target, args, enabled)?;
                }
            }
        }

        if let Some(start_menu) = windows_start_menu_dir() {
            if self.start_menu_app != self.original_start_menu_app {
                let lnk_path = start_menu.join("Rustrap.lnk");
                sync_shortcut(&lnk_path, &target, "", self.start_menu_app)?;
            }
        }

        Ok(())
    }
}

#[cfg(windows)]
pub(crate) fn windows_desktop_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE").map(|u| std::path::PathBuf::from(u).join("Desktop"))
}

#[cfg(windows)]
pub(crate) fn windows_start_menu_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|a| {
        std::path::PathBuf::from(a)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
    })
}

#[cfg(windows)]
pub(crate) fn sync_shortcut(
    lnk_path: &std::path::Path,
    target_exe: &str,
    args: &str,
    create: bool,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if !create {
        if lnk_path.is_file() {
            fs::remove_file(lnk_path)
                .map_err(|e| format!("Failed to delete shortcut '{}': {e}", lnk_path.display()))?;
        }
        return Ok(());
    }

    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let script = "$ws = New-Object -ComObject WScript.Shell; \
        $sc = $ws.CreateShortcut($env:RUSTRAP_LNK_PATH); \
        $sc.TargetPath = $env:RUSTRAP_LNK_TARGET; \
        $sc.Arguments = $env:RUSTRAP_LNK_ARGS; \
        $sc.IconLocation = ($env:RUSTRAP_LNK_TARGET + ',0'); \
        $sc.Save()";

    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .env("RUSTRAP_LNK_PATH", lnk_path)
        .env("RUSTRAP_LNK_TARGET", target_exe)
        .env("RUSTRAP_LNK_ARGS", args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Failed to invoke PowerShell for shortcut: {e}"))?;

    if !status.success() {
        return Err(format!(
            "Failed to create shortcut '{}' (exit code {status})",
            lnk_path.display()
        ));
    }

    Ok(())
}
