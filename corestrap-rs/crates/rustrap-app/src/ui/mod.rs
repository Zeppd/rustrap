mod about;
mod bootstrapper;
mod installer;
mod launch_menu;
mod settings;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use corestrap_downloader::CancelToken;
use corestrap_updater::{
    check_for_update, download_update, CheckUpdateRequest, DownloadUpdateRequest,
};
use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, Margin, Order, RichText, Shadow, Stroke,
    TextureHandle, TextureOptions, ViewportCommand,
};
use tokio::runtime::Runtime;

use crate::assets::decode_embedded_logo;
use crate::bootstrapper::{
    run_bootstrapper, BootstrapEvent, BootstrapPhase, BootstrapperConfig, LaunchTarget,
};
use crate::config::{ThemeMode, APP_VERSION, GITHUB_REPO};
use crate::installer::{detect_install_context, InstallContext};
use crate::mods::{download_emoji_font, EmojiPreset};
use crate::paths::AppPaths;
use crate::session::{ActiveSessionInfo, SessionConfig, SessionEvent, SessionHandle};
use crate::state::{AppModel, AppPage, BootstrapUiState, UpdateStatus};
use crate::theme::{apply_theme, Palette};
use crate::tray::{TrayCommand, TrayController};
use crate::ui::settings::fastflag_editor::FastFlagEditorUiState;

#[derive(Debug, Clone)]
enum UpdateDownloadEvent {
    Progress {
        latest: String,
        progress_pct: u8,
    },
    Completed {
        latest: String,
        file_path: std::path::PathBuf,
        sha256_verified: bool,
    },
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub struct StartupOptions {
    pub open_settings: bool,
    pub auto_launch: Option<LaunchTarget>,
    pub force_reinstall: bool,
    pub force_installer: bool,
    pub uninstall_mode: bool,
    pub portable_mode: bool,
    pub launch_args: Vec<String>,
}

impl StartupOptions {
    pub fn from_args<I: IntoIterator<Item = String>>(args: I) -> Self {
        let mut opts = Self::default();
        let mut passthrough = Vec::new();
        for arg in args.into_iter().skip(1) {
            match arg.to_ascii_lowercase().as_str() {
                "-settings" | "--settings" => opts.open_settings = true,
                "-player" | "--player" => opts.auto_launch = Some(LaunchTarget::Player),
                "-studio" | "--studio" => opts.auto_launch = Some(LaunchTarget::Studio),
                "-force" | "--force" => opts.force_reinstall = true,
                "-install" | "--install" | "-setup" | "--setup" => opts.force_installer = true,
                "-uninstall" | "--uninstall" => opts.uninstall_mode = true,
                "-portable" | "--portable" => opts.portable_mode = true,
                _ => passthrough.push(arg),
            }
        }
        opts.launch_args = passthrough;
        opts
    }
}

pub struct RustrapGuiApp {
    pub(crate) model: AppModel,
    pub(crate) ff_editor: FastFlagEditorUiState,
    pub(crate) logo_texture: Option<TextureHandle>,
    logo_attempted: bool,
    native_hwnd: Option<isize>,
    tray: Option<TrayController>,
    tray_attempted: bool,
    exit_requested: Arc<AtomicBool>,
    is_hidden: Arc<AtomicBool>,
    session_stop_signal: Arc<AtomicBool>,
    session: Option<SessionHandle>,
    toast_last_msg: Option<(bool, String)>,
    toast_expires_at: Option<Instant>,
    startup: Option<StartupOptions>,
    runtime: Option<Arc<Runtime>>,
    http_client: Option<Arc<reqwest::Client>>,
    update_rx: Option<Receiver<UpdateStatus>>,
    update_download_rx: Option<Receiver<UpdateDownloadEvent>>,
    emoji_rx: Option<Receiver<(EmojiPreset, Result<(), String>)>>,
    bootstrap_rx: Option<Receiver<BootstrapEvent>>,
    bootstrap_cancel: Option<CancelToken>,
}

impl RustrapGuiApp {
    pub fn new(paths: AppPaths) -> Self {
        Self::new_with_options_and_hwnd(paths, StartupOptions::default(), None)
    }

    pub fn new_with_options(paths: AppPaths, startup: StartupOptions) -> Self {
        Self::new_with_options_and_hwnd(paths, startup, None)
    }

    pub fn new_with_options_and_hwnd(
        paths: AppPaths,
        startup: StartupOptions,
        native_hwnd: Option<isize>,
    ) -> Self {
        let _ = paths.ensure_base_dirs();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .max_blocking_threads(2)
            .enable_all()
            .build()
            .ok()
            .map(Arc::new);
        let http_client = reqwest::Client::builder()
            .pool_max_idle_per_host(1)
            .pool_idle_timeout(Duration::from_secs(15))
            .build()
            .ok()
            .map(Arc::new);

        let install_ctx = std::env::current_exe()
            .map(|exe| detect_install_context(&exe, &paths))
            .unwrap_or(InstallContext::Installed);

        let mut model = AppModel::new_with_paths(paths);
        model.installer.context = install_ctx.clone();

        let should_open_installer = if startup.uninstall_mode {
            false
        } else if startup.force_installer {
            true
        } else if startup.portable_mode || startup.open_settings || startup.auto_launch.is_some() {
            false
        } else {
            cfg!(windows) && !matches!(install_ctx, InstallContext::Installed)
        };

        if startup.uninstall_mode {
            model.navigate(AppPage::Uninstaller);
        } else if should_open_installer {
            model.navigate(AppPage::Installer);
        } else if startup.open_settings && startup.auto_launch.is_none() {
            model.navigate(AppPage::Settings);
        }

        let pending_startup =
            if startup.auto_launch.is_some() && !startup.uninstall_mode && !should_open_installer {
                Some(startup)
            } else {
                None
            };

        Self {
            model,
            ff_editor: FastFlagEditorUiState::default(),
            logo_texture: None,
            logo_attempted: false,
            native_hwnd,
            tray: None,
            tray_attempted: false,
            exit_requested: Arc::new(AtomicBool::new(false)),
            is_hidden: Arc::new(AtomicBool::new(false)),
            session_stop_signal: Arc::new(AtomicBool::new(false)),
            session: None,
            toast_last_msg: None,
            toast_expires_at: None,
            startup: pending_startup,
            runtime,
            http_client,
            update_rx: None,
            update_download_rx: None,
            emoji_rx: None,
            bootstrap_rx: None,
            bootstrap_cancel: None,
        }
    }

    fn ensure_logo_loaded(&mut self, ctx: &egui::Context) {
        if self.logo_attempted {
            return;
        }
        self.logo_attempted = true;

        if let Ok(decoded) = decode_embedded_logo() {
            let color_image = ColorImage::from_rgba_unmultiplied(
                [decoded.width as usize, decoded.height as usize],
                &decoded.rgba,
            );
            self.logo_texture = Some(ctx.load_texture(
                "rustrap_logo",
                color_image,
                TextureOptions::LINEAR,
            ));
        }
    }

    pub(crate) fn start_bootstrapper(
        &mut self,
        ctx: &egui::Context,
        target: LaunchTarget,
        force_flag: bool,
        launch_args: Vec<String>,
    ) {
        if let Some(prev) = self.bootstrap_cancel.take() {
            prev.cancel();
        }
        self.bootstrap_rx = None;

        let (Some(rt), Some(client)) = (self.runtime.clone(), self.http_client.clone()) else {
            self.model.status_banner = Some((
                true,
                "HTTP runtime unavailable for Rustrap bootstrapper.".into(),
            ));
            return;
        };

        let cancel = CancelToken::new();
        let (tx, rx) = mpsc::channel();
        self.bootstrap_rx = Some(rx);
        self.bootstrap_cancel = Some(cancel.clone());

        self.model.bootstrap = BootstrapUiState {
            target,
            phase: BootstrapPhase::Connecting,
            message: format!("Connecting to Roblox CDN for {}...", target.product_name()),
            indeterminate: true,
            downloaded_bytes: 0,
            total_bytes: 0,
            logs: vec![format!("Starting Rustrap bootstrapper for {}", target.product_name())],
            show_logs: false,
            preview_mode: false,
            preview_progress: 0.0,
            return_page: AppPage::LaunchMenu,
        };
        self.model.page = AppPage::Bootstrapper;

        let cfg = BootstrapperConfig::new(
            target,
            self.model.paths.clone(),
            force_flag || self.model.app_state.force_reinstall,
            self.model.settings.use_fast_flag_manager,
            launch_args,
        );

        let repaint_ctx = ctx.clone();
        let on_event: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            repaint_ctx.request_repaint();
        });

        std::thread::spawn(move || {
            rt.block_on(run_bootstrapper(client, cfg, cancel, tx, on_event));
        });
    }

    pub(crate) fn start_bootstrapper_preview(&mut self, return_page: AppPage) {
        let strings = self.model.strings();
        self.bootstrap_rx = None;
        self.bootstrap_cancel = None;
        self.model.bootstrap = BootstrapUiState {
            target: LaunchTarget::Player,
            phase: BootstrapPhase::Downloading,
            message: strings.bs_preview_msg.to_string(),
            indeterminate: false,
            downloaded_bytes: 0,
            total_bytes: 128 * 1024 * 1024,
            logs: vec![
                "Preview mode: no files are downloaded or modified.".to_string(),
                format!(
                    "Title: {} • Theme: {:?}",
                    self.model.settings.bootstrapper_title, self.model.settings.theme
                ),
            ],
            show_logs: false,
            preview_mode: true,
            preview_progress: 0.15,
            return_page,
        };
        self.model.page = AppPage::Bootstrapper;
    }

    pub(crate) fn cancel_bootstrapper(&mut self) {
        if self.model.bootstrap.preview_mode {
            let ret = self.model.bootstrap.return_page;
            self.model.bootstrap.phase = BootstrapPhase::Cancelled;
            self.model.navigate(ret);
            return;
        }

        if let Some(token) = self.bootstrap_cancel.as_ref() {
            token.cancel();
        }
        self.model.bootstrap.message = "Cancelling...".to_string();
    }

    fn ensure_tray_initialized(&mut self, ctx: &egui::Context) {
        if self.tray_attempted {
            return;
        }
        self.tray_attempted = true;
        self.tray = TrayController::try_create(
            ctx.clone(),
            self.native_hwnd,
            Arc::clone(&self.exit_requested),
            Arc::clone(&self.is_hidden),
            Arc::clone(&self.session_stop_signal),
        );
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        self.ensure_tray_initialized(ctx);
        if let Some(tray) = self.tray.as_ref() {
            self.is_hidden.store(true, Ordering::SeqCst);
            if !tray.hide_window() {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            crate::watcher::trim_process_memory();
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    fn poll_tray_events(&mut self, ctx: &egui::Context) {
        let mut commands = Vec::new();
        if let Some(tray) = self.tray.as_ref() {
            while let Some(cmd) = tray.try_recv() {
                commands.push(cmd);
            }
        }
        for cmd in commands {
            match cmd {
                TrayCommand::Show => {
                    self.is_hidden.store(false, Ordering::SeqCst);
                    if let Some(tray) = self.tray.as_ref() {
                        tray.show_window();
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    if self.model.page == AppPage::Bootstrapper
                        && !self.model.bootstrap.is_running()
                    {
                        self.model.navigate(AppPage::LaunchMenu);
                    }
                }
                TrayCommand::OpenSettings => {
                    self.is_hidden.store(false, Ordering::SeqCst);
                    if let Some(tray) = self.tray.as_ref() {
                        tray.show_window();
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    self.model.navigate(AppPage::Settings);
                }
                TrayCommand::Exit => {
                    self.exit_requested.store(true, Ordering::SeqCst);
                    if let Some(session) = self.session.take() {
                        session.stop();
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    fn start_session(&mut self, ctx: &egui::Context, child: Option<std::process::Child>) {
        if let Some(prev) = self.session.take() {
            prev.stop();
        }
        let (Some(rt), Some(client)) = (self.runtime.clone(), self.http_client.clone()) else {
            return;
        };
        self.ensure_tray_initialized(ctx);
        let mut cfg = SessionConfig::from_settings(&self.model.settings);
        cfg.session_log_file = Some(self.model.paths.logs.join("Rustrap_Session.log"));
        let repaint_ctx = ctx.clone();
        let on_event: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            repaint_ctx.request_repaint();
        });

        self.session_stop_signal.store(false, Ordering::SeqCst);
        let is_hidden_end = Arc::clone(&self.is_hidden);
        let exit_trigger = self
            .tray
            .as_ref()
            .map(|t| t.make_exit_trigger())
            .unwrap_or_else(|| Arc::new(|| {}));
        let on_ended: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if is_hidden_end.load(Ordering::SeqCst) {
                exit_trigger();
            }
        });

        self.model.session = ActiveSessionInfo {
            running: true,
            ..Default::default()
        };
        if let Some(tray) = self.tray.as_ref() {
            tray.set_tooltip(self.model.session.tray_tooltip());
        }
        self.session = Some(SessionHandle::start_with_hooks(
            rt,
            client,
            cfg,
            child,
            Arc::clone(&self.session_stop_signal),
            on_event,
            on_ended,
        ));
    }

    fn poll_session_events(&mut self) {
        let mut ended = false;
        let mut tooltip_changed = false;

        if let Some(handle) = self.session.as_ref() {
            while let Some(ev) = handle.try_recv() {
                match ev {
                    SessionEvent::Started {
                        custom_launched,
                        rpc_connected,
                    } => {
                        self.model.session.running = true;
                        self.model.session.custom_launched = custom_launched;
                        self.model.session.rpc_connected = rpc_connected;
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
                        self.model.session.in_game = true;
                        self.model.session.place_id = place_id;
                        self.model.session.game_name = game_name;
                        self.model.session.creator_name = creator_name;
                        self.model.session.server_type = server_type;
                        self.model.session.server_location = server_location;
                        tooltip_changed = true;
                    }
                    SessionEvent::ServerLocationUpdated(loc) => {
                        self.model.session.server_location = Some(loc);
                        tooltip_changed = true;
                    }
                    SessionEvent::LeftGame => {
                        self.model.session.in_game = false;
                        self.model.session.place_id = 0;
                        self.model.session.game_name.clear();
                        self.model.session.creator_name.clear();
                        self.model.session.server_type.clear();
                        self.model.session.server_location = None;
                        tooltip_changed = true;
                    }
                    SessionEvent::Ended => {
                        self.model.session = ActiveSessionInfo::default();
                        ended = true;
                        tooltip_changed = true;
                    }
                }
            }
        }

        if ended {
            self.session = None;
        }
        if tooltip_changed {
            if let Some(tray) = self.tray.as_ref() {
                tray.set_tooltip(self.model.session.tray_tooltip());
            }
        }
    }

    fn poll_bootstrap_events(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        let mut hide_after_launch = false;
        let mut start_player_session: Option<Option<std::process::Child>> = None;
        let strings = self.model.strings();

        if let Some(rx) = self.bootstrap_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    BootstrapEvent::Stage {
                        phase,
                        message,
                        indeterminate,
                    } => {
                        self.model.bootstrap.phase = phase;
                        self.model.bootstrap.message = message;
                        self.model.bootstrap.indeterminate = indeterminate;
                    }
                    BootstrapEvent::Progress {
                        downloaded_bytes,
                        total_bytes,
                    } => {
                        self.model.bootstrap.downloaded_bytes = downloaded_bytes;
                        self.model.bootstrap.total_bytes = total_bytes;
                        if total_bytes > 0 {
                            self.model.bootstrap.indeterminate = false;
                        }
                    }
                    BootstrapEvent::Log(line) => {
                        self.model.bootstrap.logs.push(line);
                    }
                    BootstrapEvent::Finished {
                        version_guid,
                        launched,
                        spawned_child,
                        ..
                    } => {
                        self.model.bootstrap.phase = BootstrapPhase::Completed;
                        self.model.bootstrap.indeterminate = false;
                        self.model.bootstrap.message =
                            format!("{} ({version_guid})", strings.bs_completed);
                        self.model.app_state.force_reinstall = false;
                        self.model.saved_app_state.force_reinstall = false;
                        self.model.refresh_diagnostics();
                        self.model.refresh_cache_stats();
                        self.model.page = AppPage::LaunchMenu;
                        if launched && self.model.bootstrap.target == LaunchTarget::Player {
                            let child = spawned_child
                                .and_then(|c| c.lock().ok().and_then(|mut g| g.take()));
                            start_player_session = Some(child);
                        }
                        hide_after_launch = true;
                        finished = true;
                    }
                    BootstrapEvent::Cancelled => {
                        self.model.bootstrap.phase = BootstrapPhase::Cancelled;
                        self.model.bootstrap.indeterminate = false;
                        self.model.bootstrap.message = strings.bs_cancelled.to_string();
                        finished = true;
                    }
                    BootstrapEvent::Failed(err) => {
                        self.model.bootstrap.phase = BootstrapPhase::Failed;
                        self.model.bootstrap.indeterminate = false;
                        self.model.bootstrap.message = err;
                        self.model.bootstrap.show_logs = true;
                        finished = true;
                    }
                }
            }
        }

        if finished {
            self.bootstrap_rx = None;
            self.bootstrap_cancel = None;
        }
        if let Some(child) = start_player_session {
            #[cfg(windows)]
            {
                // TrayController::drop joins its Win32 thread so Local\RustrapTrayMutex
                // is released deterministically before spawning --watcher.
                let _ = self.tray.take();
                if crate::watcher::spawn_detached_watcher() {
                    drop(child);
                    std::process::exit(0);
                }
            }
            self.start_session(ctx, child);
        } else if hide_after_launch && self.model.bootstrap.target == LaunchTarget::Studio {
            #[cfg(windows)]
            {
                let _ = self.tray.take();
                std::process::exit(0);
            }
        }
        if hide_after_launch {
            self.hide_to_tray(ctx);
        }
    }

    pub(crate) fn save_settings_and_mods(&mut self, ctx: &egui::Context) {
        let strings = self.model.strings();
        match self.model.save_all() {
            Ok(Some(emoji_preset)) => {
                self.model.status_banner =
                    Some((false, strings.mods_emoji_downloading.to_string()));
                self.trigger_emoji_download(ctx, emoji_preset);
            }
            Ok(None) => {
                self.model.status_banner = Some((false, strings.settings_saved.to_string()));
            }
            Err(err) => {
                self.model.status_banner = Some((true, err));
            }
        }
    }

    fn trigger_emoji_download(&mut self, ctx: &egui::Context, preset: EmojiPreset) {
        let (Some(rt), Some(client)) = (self.runtime.clone(), self.http_client.clone()) else {
            self.model.status_banner =
                Some((true, "HTTP runtime unavailable for emoji download.".into()));
            return;
        };

        let dest = self.model.paths.emoji_font_file();
        let (tx, rx) = mpsc::channel();
        self.emoji_rx = Some(rx);
        self.model.emoji_downloading = true;
        let repaint_ctx = ctx.clone();

        std::thread::spawn(move || {
            let res = rt.block_on(download_emoji_font(&client, preset, &dest));
            let _ = tx.send((preset, res));
            repaint_ctx.request_repaint();
        });
    }

    fn poll_emoji_result(&mut self) {
        let Some(rx) = self.emoji_rx.as_ref() else {
            return;
        };

        if let Ok((preset, res)) = rx.try_recv() {
            let strings = self.model.strings();
            match res {
                Ok(()) => {
                    self.model.mark_emoji_downloaded(preset);
                    self.model.status_banner = Some((
                        false,
                        format!("{} ({})", strings.mods_emoji_done, preset.label()),
                    ));
                }
                Err(err) => {
                    self.model.emoji_downloading = false;
                    self.model.status_banner = Some((true, err));
                }
            }
            self.emoji_rx = None;
        }
    }

    pub(crate) fn trigger_update_check(&mut self, ctx: &egui::Context) {
        if matches!(self.model.update_status, UpdateStatus::Checking) {
            return;
        }

        let (Some(rt), Some(client)) = (self.runtime.clone(), self.http_client.clone()) else {
            self.model.update_status =
                UpdateStatus::Error("HTTP runtime unavailable".to_string());
            self.model.status_banner = Some((
                true,
                format!(
                    "{}: HTTP runtime unavailable",
                    self.model.strings().update_failed
                ),
            ));
            return;
        };

        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        self.model.update_status = UpdateStatus::Checking;
        let repaint_ctx = ctx.clone();

        std::thread::spawn(move || {
            let req = CheckUpdateRequest {
                current_version: APP_VERSION.to_string(),
                repository: Some(GITHUB_REPO.to_string()),
                api_url: None,
                user_agent: Some(format!("Rustrap-RustUI/{APP_VERSION}")),
                timeout_secs: Some(20),
            };

            let status = match rt.block_on(check_for_update(&client, &req)) {
                Ok(res) if res.update_available => UpdateStatus::UpdateAvailable {
                    release_url: format!(
                        "https://github.com/{GITHUB_REPO}/releases/tag/{}",
                        res.release.tag_name
                    ),
                    latest: res.release.tag_name,
                    asset_name: res.selected_asset.as_ref().map(|a| a.name.clone()),
                    download_url: res
                        .selected_asset
                        .as_ref()
                        .map(|a| a.browser_download_url.clone()),
                    expected_size: res.selected_asset.as_ref().map(|a| a.size).unwrap_or(0),
                    checksum_url: res
                        .checksum_asset
                        .as_ref()
                        .map(|a| a.browser_download_url.clone()),
                },
                Ok(res) => UpdateStatus::UpToDate {
                    latest: res.release.tag_name,
                },
                Err(err) => UpdateStatus::Error(err.to_string()),
            };

            let _ = tx.send(status);
            repaint_ctx.request_repaint();
        });
    }

    pub(crate) fn trigger_update_download(&mut self, ctx: &egui::Context) {
        let UpdateStatus::UpdateAvailable {
            latest,
            asset_name: Some(asset_name),
            download_url: Some(download_url),
            expected_size,
            checksum_url,
            ..
        } = self.model.update_status.clone()
        else {
            return;
        };

        let (Some(rt), Some(client)) = (self.runtime.clone(), self.http_client.clone()) else {
            self.model.status_banner = Some((true, "HTTP runtime unavailable".into()));
            return;
        };

        let _ = std::fs::create_dir_all(&self.model.paths.temp_updates);
        let dest_dir = self.model.paths.temp_updates.to_string_lossy().into_owned();

        let (tx, rx) = mpsc::channel();
        self.update_download_rx = Some(rx);
        self.model.update_status = UpdateStatus::Downloading {
            latest: latest.clone(),
            progress_pct: 0,
        };
        self.model.status_banner = Some((
            false,
            format!("{} {latest}...", self.model.strings().update_downloading),
        ));

        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let req = DownloadUpdateRequest {
                tag_name: latest.clone(),
                asset_name,
                download_url,
                expected_size,
                checksum_url,
                dest_dir,
                user_agent: Some(format!("Rustrap-RustUI/{APP_VERSION}")),
                header_timeout_secs: Some(30),
                stall_timeout_secs: Some(60),
                overall_timeout_secs: Some(600),
            };

            let tx_prog = tx.clone();
            let latest_prog = latest.clone();
            let ctx_prog = repaint_ctx.clone();
            let res = rt.block_on(download_update(
                &client,
                &req,
                None,
                Some(move |downloaded, total| {
                    let pct = if total > 0 {
                        ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as u8
                    } else {
                        0
                    };
                    let _ = tx_prog.send(UpdateDownloadEvent::Progress {
                        latest: latest_prog.clone(),
                        progress_pct: pct,
                    });
                    ctx_prog.request_repaint();
                }),
            ));

            match res {
                Ok(done) => {
                    let _ = tx.send(UpdateDownloadEvent::Completed {
                        latest,
                        file_path: std::path::PathBuf::from(done.file_path),
                        sha256_verified: done.sha256_verified,
                    });
                }
                Err(err) => {
                    let _ = tx.send(UpdateDownloadEvent::Failed(err.to_string()));
                }
            }
            repaint_ctx.request_repaint();
        });
    }

    fn poll_update_result(&mut self) {
        let Some(rx) = self.update_rx.as_ref() else {
            return;
        };

        if let Ok(status) = rx.try_recv() {
            let strings = self.model.strings();
            match &status {
                UpdateStatus::UpToDate { latest } => {
                    self.model.status_banner =
                        Some((false, format!("{} ({latest})", strings.update_up_to_date)));
                }
                UpdateStatus::UpdateAvailable { latest, .. } => {
                    self.model.status_banner =
                        Some((false, format!("{} ({latest})", strings.update_available)));
                }
                UpdateStatus::Error(err) => {
                    self.model.status_banner =
                        Some((true, format!("{}: {err}", strings.update_failed)));
                }
                UpdateStatus::Idle
                | UpdateStatus::Checking
                | UpdateStatus::Downloading { .. }
                | UpdateStatus::Downloaded { .. } => {}
            }
            self.model.update_status = status;
            self.update_rx = None;
        }
    }

    fn poll_update_download(&mut self) {
        let mut clear_rx = false;
        let strings = self.model.strings();

        if let Some(rx) = self.update_download_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    UpdateDownloadEvent::Progress {
                        latest,
                        progress_pct,
                    } => {
                        self.model.update_status = UpdateStatus::Downloading {
                            latest,
                            progress_pct,
                        };
                    }
                    UpdateDownloadEvent::Completed {
                        latest,
                        file_path,
                        sha256_verified,
                    } => {
                        let _ = open::that_detached(&file_path);
                        self.model.update_status = UpdateStatus::Downloaded {
                            latest: latest.clone(),
                            file_path,
                            sha256_verified,
                        };
                        self.model.status_banner = Some((
                            false,
                            format!("{} ({latest})", strings.update_downloaded_launching),
                        ));
                        clear_rx = true;
                    }
                    UpdateDownloadEvent::Failed(err) => {
                        self.model.update_status = UpdateStatus::Error(err.clone());
                        self.model.status_banner =
                            Some((true, format!("{}: {err}", strings.update_failed)));
                        clear_rx = true;
                    }
                }
            }
        }

        if clear_rx {
            self.update_download_rx = None;
        }
    }

    pub(crate) fn open_url(url: &str) {
        let _ = open::that_detached(url);
    }

    pub(crate) fn card_frame(palette: Palette) -> egui::Frame {
        egui::Frame::new()
            .fill(palette.card)
            .stroke(Stroke::new(1.0_f32, palette.card_stroke))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(12))
    }

    pub(crate) fn primary_button(text: &str, palette: Palette) -> egui::Button<'_> {
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(palette.primary)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(7))
    }

    pub(crate) fn theme_label(mode: ThemeMode, strings: crate::i18n::Strings) -> &'static str {
        match mode {
            ThemeMode::System => strings.theme_system,
            ThemeMode::Light => strings.theme_light,
            ThemeMode::Dark => strings.theme_dark,
        }
    }

    fn sync_toast_timer(&mut self, ctx: &egui::Context) {
        match &self.model.status_banner {
            None => {
                self.toast_last_msg = None;
                self.toast_expires_at = None;
            }
            Some(current) => {
                if self.toast_last_msg.as_ref() != Some(current) {
                    self.toast_last_msg = Some(current.clone());
                    let is_update_avail =
                        matches!(self.model.update_status, UpdateStatus::UpdateAvailable { .. });
                    let secs = if is_update_avail {
                        8
                    } else if current.0 {
                        6
                    } else {
                        3
                    };
                    let extra_ms = if !is_update_avail && !current.0 { 500 } else { 0 };
                    self.toast_expires_at = Some(
                        Instant::now()
                            + Duration::from_secs(secs)
                            + Duration::from_millis(extra_ms),
                    );
                }

                if let Some(expires_at) = self.toast_expires_at {
                    let now = Instant::now();
                    if now >= expires_at {
                        self.model.status_banner = None;
                        self.toast_last_msg = None;
                        self.toast_expires_at = None;
                    } else {
                        let remaining = expires_at.saturating_duration_since(now);
                        ctx.request_repaint_after(remaining.min(Duration::from_millis(200)));
                    }
                }
            }
        }
    }

    fn render_toast_overlay(&mut self, ctx: &egui::Context, palette: Palette) {
        let Some((is_error, message)) = self.model.status_banner.clone() else {
            return;
        };
        let strings = self.model.strings();
        let accent = if is_error { palette.err } else { palette.ok };
        let mut start_download = false;

        egui::Area::new(egui::Id::new("status_toast_popup"))
            .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 12.0))
            .order(Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(palette.card)
                    .stroke(Stroke::new(1.5_f32, accent))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(14, 9))
                    .shadow(Shadow {
                        offset: [0, 4],
                        blur: 14,
                        spread: 0,
                        color: Color32::from_black_alpha(110),
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(accent, if is_error { "!" } else { "i" });
                            ui.label(RichText::new(message).size(12.5).color(palette.text));
                            ui.add_space(10.0);
                            if let UpdateStatus::UpdateAvailable {
                                release_url,
                                download_url,
                                ..
                            } = &self.model.update_status
                            {
                                if download_url.is_some()
                                    && ui.small_button(strings.btn_download_update).clicked()
                                {
                                    start_download = true;
                                }
                                let url = release_url.clone();
                                if ui.small_button(strings.btn_open_release).clicked() {
                                    Self::open_url(&url);
                                }
                            }
                            if ui.small_button(strings.btn_dismiss).clicked() {
                                self.model.status_banner = None;
                                self.toast_last_msg = None;
                                self.toast_expires_at = None;
                            }
                        });
                    });
            });

        if start_download {
            self.trigger_update_download(ctx);
        }
    }
}

impl eframe::App for RustrapGuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ensure_logo_loaded(ctx);
        if let Some(startup) = self.startup.take() {
            if let Some(target) = startup.auto_launch {
                self.start_bootstrapper(ctx, target, startup.force_reinstall, startup.launch_args);
            }
        }
        self.poll_tray_events(ctx);
        self.poll_session_events();
        self.poll_update_result();
        self.poll_update_download();
        self.poll_emoji_result();
        self.poll_bootstrap_events(ctx);
        self.sync_toast_timer(ctx);

        if ctx.input(|i| i.viewport().close_requested()) {
            let in_process_active =
                self.model.session.running || self.model.bootstrap.is_running();
            if in_process_active && !self.exit_requested.load(Ordering::SeqCst) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.hide_to_tray(ctx);
            } else if let Some(session) = self.session.take() {
                session.stop();
            }
        }

        let palette = apply_theme(ctx, self.model.settings.theme, self.model.settings.rust_accent);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.bg).inner_margin(Margin::same(16)))
            .show(ctx, |ui| match self.model.page {
                AppPage::LaunchMenu => launch_menu::render(self, ctx, ui, palette),
                AppPage::About => about::render(self, ctx, ui, palette),
                AppPage::Settings => settings::render(self, ctx, ui, palette),
                AppPage::Bootstrapper => bootstrapper::render(self, ctx, ui, palette),
                AppPage::Installer => installer::render_installer(self, ctx, ui, palette),
                AppPage::Uninstaller => installer::render_uninstaller(self, ctx, ui, palette),
            });

        self.render_toast_overlay(ctx, palette);
    }
}
