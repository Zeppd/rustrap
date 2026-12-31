use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::paths::AppPaths;

#[cfg(windows)]
pub const INSTALLED_EXE_NAME: &str = "Rustrap.exe";
#[cfg(not(windows))]
pub const INSTALLED_EXE_NAME: &str = "Rustrap";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallContext {
    /// Already running from the installed location.
    Installed,
    /// Running outside install directory and no existing install was found.
    FreshInstall,
    /// Running outside install directory while an existing install is present.
    Upgrade { existing_exe: PathBuf },
}

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub install_dir: PathBuf,
    pub create_desktop_shortcut: bool,
    pub create_start_menu_shortcut: bool,
    pub register_roblox_protocol: bool,
    pub register_windows_uninstall: bool,
}

impl InstallOptions {
    pub fn default_for_paths(paths: &AppPaths) -> Self {
        Self {
            install_dir: paths.base.clone(),
            create_desktop_shortcut: true,
            create_start_menu_shortcut: true,
            register_roblox_protocol: true,
            register_windows_uninstall: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct InstallResult {
    pub install_dir: PathBuf,
    pub installed_exe: PathBuf,
}

#[derive(Debug, Clone)]
pub struct UninstallOptions {
    pub install_dir: PathBuf,
    pub keep_config: bool,
}

/// Checks whether two paths refer to the same file (case-insensitive on Windows).
pub fn same_path(a: &Path, b: &Path) -> bool {
    let ca = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let cb = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    #[cfg(windows)]
    {
        ca.to_string_lossy()
            .eq_ignore_ascii_case(&cb.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        ca == cb
    }
}

/// Determines whether Rustrap is running from its installed directory or as a setup installer.
pub fn detect_install_context(current_exe: &Path, paths: &AppPaths) -> InstallContext {
    let installed_exe = paths.base.join(INSTALLED_EXE_NAME);
    if same_path(current_exe, &installed_exe) {
        return InstallContext::Installed;
    }

    if installed_exe.is_file() {
        InstallContext::Upgrade {
            existing_exe: installed_exe,
        }
    } else {
        InstallContext::FreshInstall
    }
}

/// Installs (or upgrades) Rustrap by copying `source_exe` into `options.install_dir`,
/// registering Windows Uninstall & Roblox protocol handlers, and creating shortcuts.
pub fn perform_install(source_exe: &Path, options: &InstallOptions) -> Result<InstallResult, String> {
    let install_dir = options.install_dir.clone();
    if install_dir.as_os_str().is_empty() {
        return Err("Install directory cannot be empty.".to_string());
    }

    fs::create_dir_all(&install_dir)
        .map_err(|e| format!("Failed to create install directory: {e}"))?;

    let installed_exe = install_dir.join(INSTALLED_EXE_NAME);

    if !same_path(source_exe, &installed_exe) {
        copy_executable_with_retry(source_exe, &installed_exe)?;
    }

    #[cfg(windows)]
    {
        let exe_str = installed_exe.to_string_lossy().into_owned();
        let dir_str = install_dir.to_string_lossy().into_owned();

        if options.register_windows_uninstall {
            register_windows_uninstall_entry(&dir_str, &exe_str)?;
        }

        if options.register_roblox_protocol {
            register_roblox_protocols(&exe_str)?;
        }

        if options.create_desktop_shortcut {
            if let Some(desktop) = crate::shortcuts::windows_desktop_dir() {
                crate::shortcuts::sync_shortcut(
                    &desktop.join("Rustrap.lnk"),
                    &exe_str,
                    "",
                    true,
                )?;
            }
        }

        if options.create_start_menu_shortcut {
            if let Some(start_menu) = crate::shortcuts::windows_start_menu_dir() {
                let folder = start_menu.join("Rustrap");
                let _ = fs::create_dir_all(&folder);
                crate::shortcuts::sync_shortcut(&folder.join("Rustrap.lnk"), &exe_str, "", true)?;
                crate::shortcuts::sync_shortcut(
                    &folder.join("Launch Roblox.lnk"),
                    &exe_str,
                    "-player",
                    true,
                )?;
                crate::shortcuts::sync_shortcut(
                    &folder.join("Rustrap Settings.lnk"),
                    &exe_str,
                    "-settings",
                    true,
                )?;
            }
        }
    }

    Ok(InstallResult {
        install_dir,
        installed_exe,
    })
}

fn copy_executable_with_retry(src: &Path, dst: &Path) -> Result<(), String> {
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::copy(src, dst) {
            Ok(_) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
        }
    }

    Err(format!(
        "Failed to copy '{}' to '{}': {} (close any running Rustrap window and retry)",
        src.display(),
        dst.display(),
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".into())
    ))
}

/// Launches the newly installed Rustrap executable.
pub fn launch_installed_exe(exe_path: &Path) -> Result<(), String> {
    Command::new(exe_path)
        .spawn()
        .map_err(|e| format!("Failed to launch '{}': {e}", exe_path.display()))?;
    Ok(())
}

/// Uninstalls Rustrap: removes registry entries, shortcuts, runtime folders,
/// optionally removes configs, and schedules self-deletion of `Rustrap.exe` on Windows.
pub fn perform_uninstall(options: &UninstallOptions, paths: &AppPaths) -> Result<(), String> {
    let install_dir = &options.install_dir;

    #[cfg(windows)]
    {
        unregister_windows_entries();
        remove_windows_shortcuts();
    }

    // Remove runtime/cache directories
    for dir in [
        install_dir.join("Versions"),
        install_dir.join("Downloads"),
        install_dir.join("Logs"),
        install_dir.join("Icons"),
        paths.temp.clone(),
    ] {
        if dir.is_dir() {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    for file in [
        install_dir.join("PlayerState.json"),
        install_dir.join("StudioState.json"),
    ] {
        if file.is_file() {
            let _ = fs::remove_file(&file);
        }
    }

    if !options.keep_config {
        for dir in [
            install_dir.join("Modifications"),
            install_dir.join("FastFlagProfiles"),
            install_dir.join("Backups"),
        ] {
            if dir.is_dir() {
                let _ = fs::remove_dir_all(&dir);
            }
        }
        for file in [
            install_dir.join("Settings.json"),
            install_dir.join("State.json"),
        ] {
            if file.is_file() {
                let _ = fs::remove_file(&file);
            }
        }
    }

    let installed_exe = install_dir.join(INSTALLED_EXE_NAME);
    #[cfg(windows)]
    {
        schedule_windows_self_delete(&installed_exe, install_dir, !options.keep_config);
    }
    #[cfg(not(windows))]
    {
        if installed_exe.is_file() {
            let _ = fs::remove_file(&installed_exe);
        }
        if !options.keep_config && install_dir.is_dir() {
            let _ = fs::remove_dir_all(install_dir);
        }
    }

    Ok(())
}

#[cfg(windows)]
fn run_reg(args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let status = Command::new("reg.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Failed to invoke reg.exe: {e}"))?;

    if !status.success() {
        return Err(format!("reg.exe exited with status {status}"));
    }
    Ok(())
}

#[cfg(windows)]
fn register_windows_uninstall_entry(install_dir: &str, exe_path: &str) -> Result<(), String> {
    use crate::config::{APP_VERSION, GITHUB_URL};

    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rustrap";
    let icon = format!("{exe_path},0");
    let uninstall_cmd = format!("\"{exe_path}\" -uninstall");

    let pairs: &[(&str, &str, &str)] = &[
        ("DisplayName", "REG_SZ", "Rustrap"),
        ("DisplayVersion", "REG_SZ", APP_VERSION),
        ("DisplayIcon", "REG_SZ", &icon),
        ("Publisher", "REG_SZ", "Zeppd"),
        ("URLInfoAbout", "REG_SZ", GITHUB_URL),
        ("InstallLocation", "REG_SZ", install_dir),
        ("UninstallString", "REG_SZ", &uninstall_cmd),
        ("NoModify", "REG_DWORD", "1"),
        ("NoRepair", "REG_DWORD", "1"),
    ];

    for (name, ty, val) in pairs {
        run_reg(&["add", key, "/v", name, "/t", ty, "/d", val, "/f"])?;
    }
    Ok(())
}

#[cfg(windows)]
fn register_roblox_protocols(exe_path: &str) -> Result<(), String> {
    let icon = format!("{exe_path},0");
    let cmd = format!("\"{exe_path}\" -player \"%1\"");

    for scheme in ["roblox-player", "roblox"] {
        let base = format!(r"HKCU\Software\Classes\{scheme}");
        let icon_key = format!(r"{base}\DefaultIcon");
        let cmd_key = format!(r"{base}\shell\open\command");

        run_reg(&["add", &base, "/ve", "/t", "REG_SZ", "/d", "URL: Roblox Protocol", "/f"])?;
        run_reg(&["add", &base, "/v", "URL Protocol", "/t", "REG_SZ", "/d", "", "/f"])?;
        run_reg(&["add", &icon_key, "/ve", "/t", "REG_SZ", "/d", &icon, "/f"])?;
        run_reg(&["add", &cmd_key, "/ve", "/t", "REG_SZ", "/d", &cmd, "/f"])?;
    }
    Ok(())
}

#[cfg(windows)]
fn unregister_windows_entries() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let _ = run_reg(&[
        "delete",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rustrap",
        "/f",
    ]);

    for scheme in ["roblox-player", "roblox"] {
        let cmd_key = format!(r"HKCU\Software\Classes\{scheme}\shell\open\command");
        let output = Command::new("reg.exe")
            .args(["query", &cmd_key, "/ve"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            if stdout.contains("rustrap.exe") {
                let base = format!(r"HKCU\Software\Classes\{scheme}");
                let _ = run_reg(&["delete", &base, "/f"]);
            }
        }
    }
}

#[cfg(windows)]
fn remove_windows_shortcuts() {
    if let Some(desktop) = crate::shortcuts::windows_desktop_dir() {
        for name in [
            "Rustrap.lnk",
            "Launch Roblox.lnk",
            "Launch Roblox Studio.lnk",
            "Rustrap Settings.lnk",
        ] {
            let p = desktop.join(name);
            if p.is_file() {
                let _ = fs::remove_file(p);
            }
        }
    }

    if let Some(start_menu) = crate::shortcuts::windows_start_menu_dir() {
        let legacy = start_menu.join("Rustrap.lnk");
        if legacy.is_file() {
            let _ = fs::remove_file(legacy);
        }
        let folder = start_menu.join("Rustrap");
        if folder.is_dir() {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

#[cfg(windows)]
fn schedule_windows_self_delete(exe_path: &Path, install_dir: &Path, remove_dir: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let exe_str = exe_path.to_string_lossy();
    let dir_str = install_dir.to_string_lossy();
    let script = if remove_dir {
        format!(
            "ping 127.0.0.1 -n 3 > nul & del /F /Q \"{exe_str}\" & rmdir /S /Q \"{dir_str}\""
        )
    } else {
        format!("ping 127.0.0.1 -n 3 > nul & del /F /Q \"{exe_str}\"")
    };

    let _ = Command::new("cmd.exe")
        .args(["/C", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}
