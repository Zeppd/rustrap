use std::sync::atomic::AtomicBool;
#[cfg(windows)]
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Show,
    OpenSettings,
    Exit,
}

#[cfg(windows)]
#[derive(Debug)]
enum TrayAction {
    SetTooltip(String),
    ShutdownAndExit,
    Shutdown,
}

#[cfg(windows)]
pub struct TrayController {
    rx: Receiver<TrayCommand>,
    action_tx: std::sync::mpsc::Sender<TrayAction>,
    worker: Option<std::thread::JoinHandle<()>>,
    native_hwnd: Option<isize>,
    is_hidden: Arc<AtomicBool>,
}

#[cfg(not(windows))]
pub struct TrayController {
    rx: Receiver<TrayCommand>,
}

#[cfg(windows)]
fn win32_show_window(hwnd_raw: Option<isize>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    if let Some(raw) = hwnd_raw {
        if raw != 0 {
            let hwnd = raw as *mut core::ffi::c_void;
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
    }
}

#[cfg(windows)]
fn win32_hide_window(hwnd_raw: Option<isize>) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

    if let Some(raw) = hwnd_raw {
        if raw != 0 {
            let hwnd = raw as *mut core::ffi::c_void;
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
            return true;
        }
    }
    false
}

#[cfg(windows)]
fn win32_close_window(hwnd_raw: Option<isize>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

    if let Some(raw) = hwnd_raw {
        if raw != 0 {
            let hwnd = raw as *mut core::ffi::c_void;
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
    }
}

impl TrayController {
    /// Creates a Windows system tray icon on a dedicated thread with its own
    /// Win32 message loop (`PeekMessageW` / `TranslateMessage` / `DispatchMessageW`).
    ///
    /// Keeping the tray icon and Win32 message pump on a dedicated thread ensures
    /// left-click, double-click, and right-click context menus remain responsive
    /// even when the main `eframe` window is hidden via `SW_HIDE`.
    #[cfg(windows)]
    pub fn try_create(
        ctx: egui::Context,
        native_hwnd: Option<isize>,
        exit_requested: Arc<AtomicBool>,
        is_hidden: Arc<AtomicBool>,
        session_stop_signal: Arc<AtomicBool>,
    ) -> Option<Self> {
        use std::sync::mpsc;
        use std::time::Duration;
        use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
        use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        };

        let logo = crate::assets::decode_embedded_logo().ok()?;
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (action_tx, action_rx) = mpsc::channel::<TrayAction>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<bool>(1);
        let is_hidden_thread = Arc::clone(&is_hidden);

        let spawn_res = std::thread::Builder::new()
            .name("rustrap-win32-tray".to_string())
            .spawn(move || {
                // Ensure only one Rustrap tray icon exists across both GUI and --watcher processes.
                let Some(_tray_guard) = crate::watcher::acquire_tray_mutex() else {
                    let _ = ready_tx.send(false);
                    return;
                };

                let Ok(icon) = Icon::from_rgba(logo.rgba, logo.width, logo.height) else {
                    let _ = ready_tx.send(false);
                    return;
                };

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

                let Ok(tray_icon) = TrayIconBuilder::new()
                    .with_id("rustrap_tray")
                    .with_menu(Box::new(menu))
                    .with_tooltip("Rustrap")
                    .with_icon(icon)
                    .build()
                else {
                    let _ = ready_tx.send(false);
                    return;
                };

                let _ = ready_tx.send(true);

                let menu_rx = MenuEvent::receiver();
                let tray_rx = TrayIconEvent::receiver();
                let mut msg: MSG = unsafe { std::mem::zeroed() };

                let perform_clean_exit = |tray_icon: tray_icon::TrayIcon| {
                    exit_requested.store(true, Ordering::SeqCst);
                    session_stop_signal.store(true, Ordering::SeqCst);
                    // Drop tray_icon first so Shell_NotifyIconW(NIM_DELETE) removes the icon cleanly
                    drop(tray_icon);
                    let _ = cmd_tx.send(TrayCommand::Exit);
                    win32_close_window(native_hwnd);
                    ctx.request_repaint();
                    // When the eframe window is hidden via SW_HIDE, winit/eframe may not pump
                    // App::update() to process WM_CLOSE. Give it a short window to exit cleanly,
                    // then terminate so the process never lingers in the background.
                    std::thread::sleep(Duration::from_millis(350));
                    std::process::exit(0);
                };

                loop {
                    // Pump all Win32 messages for this thread's hidden tray window & popup menu
                    unsafe {
                        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }

                    // Handle GUI / Session -> Tray thread actions
                    while let Ok(action) = action_rx.try_recv() {
                        match action {
                            TrayAction::SetTooltip(text) => {
                                let _ = tray_icon.set_tooltip(Some(text));
                            }
                            TrayAction::ShutdownAndExit => {
                                perform_clean_exit(tray_icon);
                                return;
                            }
                            TrayAction::Shutdown => {
                                drop(tray_icon);
                                return;
                            }
                        }
                    }

                    let mut woke = false;

                    while let Ok(ev) = menu_rx.try_recv() {
                        let cmd = if ev.id == show_id {
                            Some(TrayCommand::Show)
                        } else if ev.id == settings_id {
                            Some(TrayCommand::OpenSettings)
                        } else if ev.id == exit_id {
                            Some(TrayCommand::Exit)
                        } else {
                            None
                        };

                        if let Some(cmd) = cmd {
                            match cmd {
                                TrayCommand::Show | TrayCommand::OpenSettings => {
                                    is_hidden_thread.store(false, Ordering::SeqCst);
                                    win32_show_window(native_hwnd);
                                }
                                TrayCommand::Exit => {
                                    perform_clean_exit(tray_icon);
                                    return;
                                }
                            }
                            if cmd_tx.send(cmd).is_err() {
                                drop(tray_icon);
                                return;
                            }
                            woke = true;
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
                            is_hidden_thread.store(false, Ordering::SeqCst);
                            win32_show_window(native_hwnd);
                            if cmd_tx.send(TrayCommand::Show).is_err() {
                                drop(tray_icon);
                                return;
                            }
                            woke = true;
                        }
                    }

                    if woke {
                        ctx.request_repaint();
                    }

                    std::thread::sleep(Duration::from_millis(16));
                }
            });

        let Ok(worker) = spawn_res else {
            return None;
        };

        match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(true) => Some(Self {
                rx: cmd_rx,
                action_tx,
                worker: Some(worker),
                native_hwnd,
                is_hidden,
            }),
            _ => {
                let _ = action_tx.send(TrayAction::Shutdown);
                let _ = worker.join();
                None
            }
        }
    }

    #[cfg(not(windows))]
    pub fn try_create(
        _ctx: egui::Context,
        _native_hwnd: Option<isize>,
        _exit_requested: Arc<AtomicBool>,
        _is_hidden: Arc<AtomicBool>,
        _session_stop_signal: Arc<AtomicBool>,
    ) -> Option<Self> {
        None
    }

    pub fn try_recv(&self) -> Option<TrayCommand> {
        self.rx.try_recv().ok()
    }

    /// Hides the main window natively via Win32 `SW_HIDE`. Returns `true` if handled natively.
    pub fn hide_window(&self) -> bool {
        #[cfg(windows)]
        {
            if win32_hide_window(self.native_hwnd) {
                self.is_hidden.store(true, Ordering::SeqCst);
                return true;
            }
            false
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Restores the main window natively via Win32 `SW_SHOW` + `SW_RESTORE` + `SetForegroundWindow`.
    pub fn show_window(&self) {
        #[cfg(windows)]
        {
            self.is_hidden.store(false, Ordering::SeqCst);
            win32_show_window(self.native_hwnd);
        }
    }

    /// Updates the system tray hover tooltip (e.g., current Roblox game & server location).
    pub fn set_tooltip(&self, text: impl Into<String>) {
        #[cfg(windows)]
        {
            let _ = self.action_tx.send(TrayAction::SetTooltip(text.into()));
        }
        #[cfg(not(windows))]
        {
            let _ = text;
        }
    }

    /// Returns a thread-safe closure that cleanly removes the tray icon and exits the app.
    pub fn make_exit_trigger(&self) -> Arc<dyn Fn() + Send + Sync> {
        #[cfg(windows)]
        {
            let tx = self.action_tx.clone();
            Arc::new(move || {
                let _ = tx.send(TrayAction::ShutdownAndExit);
            })
        }
        #[cfg(not(windows))]
        {
            Arc::new(|| {})
        }
    }
}

#[cfg(windows)]
impl Drop for TrayController {
    fn drop(&mut self) {
        let _ = self.action_tx.send(TrayAction::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
