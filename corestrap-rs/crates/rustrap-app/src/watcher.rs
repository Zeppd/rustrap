use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

use crate::config::AppSettings;
use crate::paths::AppPaths;
#[cfg(windows)]
use crate::session::ActiveSessionInfo;
use crate::session::{SessionConfig, SessionEvent, SessionHandle};

/// Asks Windows to trim unused working-set pages from the current process.
/// On non-Windows targets this is a no-op.
pub fn trim_process_memory() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        unsafe {
            let handle = GetCurrentProcess();
            let _ = K32EmptyWorkingSet(handle);
        }
    }
}

/// Returns `true` if CLI arguments request headless background watcher mode.
pub fn is_watcher_mode<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().skip(1).any(|a| {
        let lower = a.as_ref().to_ascii_lowercase();
        lower == "--watcher" || lower == "-watcher"
    })
}

/// Spawns a detached `Rustrap.exe --watcher` background process that runs without
/// `eframe`/`winit`/OpenGL so memory usage while playing Roblox stays minimal (~5-10 MB).
pub fn spawn_detached_watcher() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    Command::new(exe).arg("--watcher").spawn().is_ok()
}

/// Spawns the Rustrap GUI window (used when clicking Open Rustrap / Settings in watcher tray).
#[cfg(windows)]
fn spawn_gui(open_settings: bool) {
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = Command::new(exe);
        if open_settings {
            cmd.arg("-settings");
        }
        let _ = cmd.spawn();
    }
}

/// Runs the ultra-lightweight headless watcher process (no OpenGL / no `eframe` window):
/// - Holds a single-instance Win32 mutex (`Local\RustrapWatcherMutex`)
/// - Runs `SessionHandle` (ActivityWatcher + Discord Rich Presence + Server Location + Custom Integrations)
/// - Hosts the Windows System Tray icon & context menu (Open Rustrap / Settings / Exit)
/// - Automatically removes the tray icon and exits cleanly once Roblox closes
pub fn run_headless_watcher(paths: AppPaths) {
    let _ = paths.ensure_base_dirs();

    #[cfg(windows)]
    let _mutex_guard = match acquire_watcher_mutex() {
        Some(guard) => guard,
        None => return, // Another watcher instance is already running
    };

    let (settings, _) = AppSettings::load(&paths.settings_file);

    let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(2)
        .enable_all()
        .build()
    else {
        return;
    };
    let rt = Arc::new(rt);

    let Ok(client) = reqwest::Client::builder()
        .pool_max_idle_per_host(1)
        .pool_idle_timeout(Duration::from_secs(15))
        .build()
    else {
        return;
    };
    let client = Arc::new(client);

    let mut cfg = SessionConfig::from_settings(&settings);
    cfg.session_log_file = Some(paths.logs.join("Rustrap_Session.log"));
    cfg.monitor_roblox_process = true;

    let stop_flag = Arc::new(AtomicBool::new(false));
    let session = SessionHandle::start_with_hooks(
        rt,
        client,
        cfg,
        None,
        Arc::clone(&stop_flag),
        Arc::new(|| {}),
        Arc::new(|| {}),
    );

    #[cfg(windows)]
    run_windows_tray_loop(session, stop_flag);

    #[cfg(not(windows))]
    {
        while !stop_flag.load(Ordering::SeqCst) {
            if let Some(SessionEvent::Ended) = session.try_recv() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(windows)]
pub(crate) struct MutexGuard(*mut core::ffi::c_void);

#[cfg(windows)]
impl Drop for MutexGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn acquire_named_mutex(name_utf8: &str) -> Option<MutexGuard> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *const core::ffi::c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> *mut core::ffi::c_void;
    }

    let name: Vec<u16> = name_utf8.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return None;
        }
        Some(MutexGuard(handle))
    }
}

#[cfg(windows)]
pub(crate) fn acquire_watcher_mutex() -> Option<MutexGuard> {
    acquire_named_mutex("Local\\RustrapWatcherMutex")
}

#[cfg(windows)]
pub(crate) fn acquire_tray_mutex() -> Option<MutexGuard> {
    acquire_named_mutex("Local\\RustrapTrayMutex")
}

#[cfg(windows)]
fn run_windows_tray_loop(session: SessionHandle, stop_flag: Arc<AtomicBool>) {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };

    // Ensure only one Rustrap tray icon exists across both GUI and --watcher processes.
    // Retry briefly in case the GUI process is finishing its handoff drop.
    let tray_deadline = Instant::now() + Duration::from_secs(1);
    let _tray_guard = loop {
        if let Some(guard) = acquire_tray_mutex() {
            break guard;
        }
        if Instant::now() >= tray_deadline {
            stop_flag.store(true, Ordering::SeqCst);
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    };

    let tray_icon = crate::assets::decode_embedded_logo().ok().and_then(|logo| {
        let icon = Icon::from_rgba(logo.rgba, logo.width, logo.height).ok()?;
        let show_item = MenuItem::new("Open Rustrap", true, None);
        let settings_item = MenuItem::new("Settings", true, None);
        let exit_item = MenuItem::new("Exit", true, None);
        let show_id = show_item.id().clone();
        let settings_id = settings_item.id().clone();
        let exit_id = exit_item.id().clone();

        let menu = Menu::new();
        let _ = menu.append(&show_item);
        let _ = menu.append(&settings_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&exit_item);

        let tray = TrayIconBuilder::new()
            .with_id("rustrap_tray")
            .with_menu(Box::new(menu))
            .with_tooltip("Rustrap - Roblox running")
            .with_icon(icon)
            .build()
            .ok()?;

        Some((tray, show_id, settings_id, exit_id))
    });

    // Trim working set right after tray & session startup
    trim_process_memory();

    let mut info = ActiveSessionInfo {
        running: true,
        ..Default::default()
    };
    let menu_rx = MenuEvent::receiver();
    let tray_rx = TrayIconEvent::receiver();
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut last_trim = Instant::now();

    loop {
        unsafe {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // Handle tray menu clicks
        if let Some((_, ref show_id, ref settings_id, ref exit_id)) = tray_icon {
            while let Ok(ev) = menu_rx.try_recv() {
                if ev.id == *show_id {
                    spawn_gui(false);
                } else if ev.id == *settings_id {
                    spawn_gui(true);
                } else if ev.id == *exit_id {
                    stop_flag.store(true, Ordering::SeqCst);
                    drop(tray_icon);
                    // Wait briefly for SessionHandle to clear Discord RPC & auto-close apps
                    let deadline = Instant::now() + Duration::from_millis(800);
                    while Instant::now() < deadline {
                        if let Some(SessionEvent::Ended) = session.try_recv() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    return;
                }
            }

            while let Ok(ev) = tray_rx.try_recv() {
                let clicked = matches!(
                    ev,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );
                if clicked {
                    spawn_gui(false);
                }
            }
        }

        // Poll session events to update tooltip or exit cleanly when Roblox closes
        let mut tooltip_changed = false;
        while let Some(ev) = session.try_recv() {
            match ev {
                SessionEvent::Started {
                    custom_launched,
                    rpc_connected,
                } => {
                    info.running = true;
                    info.custom_launched = custom_launched;
                    info.rpc_connected = rpc_connected;
                    tooltip_changed = true;
                }
                SessionEvent::InGame {
                    place_id,
                    game_name,
                    creator_name,
                    server_type,
                    server_location,
                    ..
                } => {
                    info.in_game = true;
                    info.place_id = place_id;
                    info.game_name = game_name;
                    info.creator_name = creator_name;
                    info.server_type = server_type;
                    info.server_location = server_location;
                    tooltip_changed = true;
                }
                SessionEvent::ServerLocationUpdated(loc) => {
                    info.server_location = Some(loc);
                    tooltip_changed = true;
                }
                SessionEvent::LeftGame => {
                    info.in_game = false;
                    info.place_id = 0;
                    info.game_name.clear();
                    info.creator_name.clear();
                    info.server_type.clear();
                    info.server_location = None;
                    tooltip_changed = true;
                    trim_process_memory();
                }
                SessionEvent::Ended => {
                    drop(tray_icon);
                    return;
                }
            }
        }

        if tooltip_changed {
            if let Some((ref tray, ..)) = tray_icon {
                let _ = tray.set_tooltip(Some(info.tray_tooltip()));
            }
        }

        if last_trim.elapsed() >= Duration::from_secs(30) {
            last_trim = Instant::now();
            trim_process_memory();
        }

        std::thread::sleep(Duration::from_millis(25));
    }
}
