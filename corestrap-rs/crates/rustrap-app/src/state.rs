use std::fs;
use std::path::{Path, PathBuf};

use corestrap_downloader::{create_zip, CreateZipRequest, CreateZipResult, ZipEntrySpec};
use corestrap_files::{
    backup_config, clean_cache, inspect_backup, restore_backup, scan_cache, BackupConfigRequest,
    CacheStats, CleanCacheRequest, CleanCacheResult, InspectBackupResult, RestoreConfigRequest,
    ScanCacheRequest,
};

use crate::bootstrapper::{BootstrapPhase, LaunchTarget};
use crate::config::{AppSettings, AppState, DistributionState, ThemeMode};
use crate::fastflags_ui::FastFlagsController;
use crate::i18n::{Locale, Strings};
use crate::installer::{InstallContext, InstallOptions};
use crate::mods::{EmojiPreset, ModsState};
use crate::paths::AppPaths;
use crate::session::ActiveSessionInfo;
use crate::shortcuts::ShortcutsState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    LaunchMenu,
    About,
    Settings,
    Bootstrapper,
    Installer,
    Uninstaller,
}

#[derive(Debug, Clone)]
pub struct InstallerUiState {
    pub context: InstallContext,
    pub install_dir_text: String,
    pub create_desktop_shortcut: bool,
    pub create_start_menu_shortcut: bool,
    pub register_roblox_protocol: bool,
    pub register_windows_uninstall: bool,
    pub installed_exe: Option<PathBuf>,
    pub keep_config_on_uninstall: bool,
    pub uninstall_completed: bool,
    pub error: Option<String>,
}

impl InstallerUiState {
    pub fn new(paths: &AppPaths, context: InstallContext) -> Self {
        let defaults = InstallOptions::default_for_paths(paths);
        Self {
            context,
            install_dir_text: defaults.install_dir.to_string_lossy().into_owned(),
            create_desktop_shortcut: defaults.create_desktop_shortcut,
            create_start_menu_shortcut: defaults.create_start_menu_shortcut,
            register_roblox_protocol: defaults.register_roblox_protocol,
            register_windows_uninstall: defaults.register_windows_uninstall,
            installed_exe: None,
            keep_config_on_uninstall: true,
            uninstall_completed: false,
            error: None,
        }
    }

    pub fn to_install_options(&self) -> InstallOptions {
        InstallOptions {
            install_dir: PathBuf::from(self.install_dir_text.trim()),
            create_desktop_shortcut: self.create_desktop_shortcut,
            create_start_menu_shortcut: self.create_start_menu_shortcut,
            register_roblox_protocol: self.register_roblox_protocol,
            register_windows_uninstall: self.register_windows_uninstall,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BootstrapUiState {
    pub target: LaunchTarget,
    pub phase: BootstrapPhase,
    pub message: String,
    pub indeterminate: bool,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub logs: Vec<String>,
    pub show_logs: bool,
    pub preview_mode: bool,
    pub preview_progress: f32,
    pub return_page: AppPage,
}

impl Default for BootstrapUiState {
    fn default() -> Self {
        Self {
            target: LaunchTarget::Player,
            phase: BootstrapPhase::Connecting,
            message: String::new(),
            indeterminate: true,
            downloaded_bytes: 0,
            total_bytes: 0,
            logs: Vec::new(),
            show_logs: false,
            preview_mode: false,
            preview_progress: 0.0,
            return_page: AppPage::LaunchMenu,
        }
    }
}

impl BootstrapUiState {
    pub fn is_running(&self) -> bool {
        matches!(
            self.phase,
            BootstrapPhase::Connecting
                | BootstrapPhase::CheckingVersion
                | BootstrapPhase::Downloading
                | BootstrapPhase::Extracting
                | BootstrapPhase::ApplyingMods
                | BootstrapPhase::Launching
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Integrations,
    Behaviour,
    Mods,
    FastFlags,
    Appearance,
    Shortcuts,
    Rustrap,
    About,
}

impl SettingsTab {
    pub const PRIMARY: [SettingsTab; 6] = [
        SettingsTab::Integrations,
        SettingsTab::Behaviour,
        SettingsTab::Mods,
        SettingsTab::FastFlags,
        SettingsTab::Appearance,
        SettingsTab::Shortcuts,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate {
        latest: String,
    },
    UpdateAvailable {
        latest: String,
        release_url: String,
        asset_name: Option<String>,
        download_url: Option<String>,
        expected_size: u64,
        checksum_url: Option<String>,
    },
    Downloading {
        latest: String,
        progress_pct: u8,
    },
    Downloaded {
        latest: String,
        file_path: PathBuf,
        sha256_verified: bool,
    },
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingConfirm {
    None,
    LeaveUnsaved,
    DeleteProfile(String),
    CleanCache,
    RestoreBackup {
        zip_path: PathBuf,
        file_count: usize,
    },
}

pub struct AppModel {
    pub paths: AppPaths,
    pub settings: AppSettings,
    pub saved_settings: AppSettings,
    pub app_state: AppState,
    pub saved_app_state: AppState,
    pub fastflags: FastFlagsController,
    pub mods: ModsState,
    pub shortcuts: ShortcutsState,
    pub locale: Locale,
    pub page: AppPage,
    pub active_tab: SettingsTab,
    pub fastflag_editor_open: bool,
    pub update_status: UpdateStatus,
    pub emoji_downloading: bool,
    pub status_banner: Option<(bool, String)>,
    pub player_exe: Option<PathBuf>,
    pub studio_exe: Option<PathBuf>,
    pub player_version_guid: Option<String>,
    pub studio_version_guid: Option<String>,
    pub bootstrap: BootstrapUiState,
    pub installer: InstallerUiState,
    pub session: ActiveSessionInfo,
    pub cache_stats: CacheStats,
    pub clean_logs: bool,
    pub clean_downloads: bool,
    pub export_config: bool,
    pub export_logs: bool,
    pub selected_integration_idx: Option<usize>,
    pub pending_confirm: PendingConfirm,
}

impl AppModel {
    pub fn new_with_paths(paths: AppPaths) -> Self {
        let (settings, settings_warn) = AppSettings::load(&paths.settings_file);
        let (app_state, state_warn) = AppState::load(&paths.state_file);
        let locale = Locale::from_setting(&settings.locale);

        let mut fastflags = FastFlagsController::new();
        let ff_warn = fastflags.load(&paths);

        let mods = ModsState::detect(&paths);
        let shortcuts = ShortcutsState::detect(&paths);

        let first_warn = settings_warn.or(state_warn).or(ff_warn);

        let installer = InstallerUiState::new(&paths, InstallContext::Installed);

        let mut model = Self {
            paths,
            saved_settings: settings.clone(),
            settings,
            saved_app_state: app_state.clone(),
            app_state,
            fastflags,
            mods,
            shortcuts,
            locale,
            page: AppPage::LaunchMenu,
            active_tab: SettingsTab::Integrations,
            fastflag_editor_open: false,
            update_status: UpdateStatus::Idle,
            emoji_downloading: false,
            status_banner: first_warn.map(|w| (true, w)),
            player_exe: None,
            studio_exe: None,
            player_version_guid: None,
            studio_version_guid: None,
            bootstrap: BootstrapUiState::default(),
            installer,
            session: ActiveSessionInfo::default(),
            cache_stats: CacheStats::default(),
            clean_logs: true,
            clean_downloads: true,
            export_config: true,
            export_logs: true,
            selected_integration_idx: None,
            pending_confirm: PendingConfirm::None,
        };
        model.refresh_diagnostics();
        model.refresh_cache_stats();
        model
    }

    pub fn strings(&self) -> Strings {
        Strings::for_locale(self.locale)
    }

    pub fn fastflag_count(&self) -> usize {
        self.fastflags.flag_count()
    }

    pub fn is_dirty(&self) -> bool {
        self.settings != self.saved_settings
            || self.app_state != self.saved_app_state
            || self.fastflags.is_dirty()
            || self.mods.is_dirty()
            || self.shortcuts.is_dirty()
    }

    pub fn navigate(&mut self, page: AppPage) {
        self.page = page;
        self.pending_confirm = PendingConfirm::None;
        if page == AppPage::Settings {
            self.refresh_diagnostics();
            self.refresh_cache_stats();
        }
    }

    pub fn request_back_to_launch(&mut self) {
        if self.is_dirty() {
            self.pending_confirm = PendingConfirm::LeaveUnsaved;
        } else {
            self.fastflag_editor_open = false;
            self.navigate(AppPage::LaunchMenu);
        }
    }

    pub fn refresh_diagnostics(&mut self) {
        self.player_exe = self.paths.detect_installed_roblox_player();
        self.studio_exe = self.paths.detect_installed_roblox_studio();
        let (ps, _) = DistributionState::load(&self.paths.player_state_file());
        let (ss, _) = DistributionState::load(&self.paths.studio_state_file());
        self.player_version_guid = (!ps.version_guid.is_empty()).then_some(ps.version_guid);
        self.studio_version_guid = (!ss.version_guid.is_empty()).then_some(ss.version_guid);
    }

    pub fn set_theme(&mut self, mode: ThemeMode) {
        self.settings.theme = mode;
        if self.page == AppPage::LaunchMenu {
            self.persist_quick_settings();
        }
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
        self.settings.locale = locale.to_setting().to_string();
        if self.page == AppPage::LaunchMenu {
            self.persist_quick_settings();
        }
    }

    fn persist_quick_settings(&mut self) {
        match self.settings.save(&self.paths.settings_file) {
            Ok(()) => {
                self.saved_settings = self.settings.clone();
                self.status_banner = Some((false, self.strings().settings_saved.to_string()));
            }
            Err(err) => {
                self.status_banner = Some((true, err));
            }
        }
    }

    /// Activity Tracking cascade-off semantics matching C# IntegrationsViewModel.
    pub fn set_activity_tracking(&mut self, enabled: bool) {
        self.settings.enable_activity_tracking = enabled;
        if !enabled {
            self.settings.show_server_details = false;
            self.settings.use_disable_app_patch = false;
            self.settings.use_discord_rich_presence = false;
            self.settings.hide_rpc_buttons = true;
            self.settings.show_account_on_rich_presence = false;
        }
    }

    /// Discord Rich Presence cascade-off semantics matching C# IntegrationsViewModel.
    pub fn set_discord_rpc(&mut self, enabled: bool) {
        self.settings.use_discord_rich_presence = enabled;
        if !enabled {
            self.settings.hide_rpc_buttons = true;
            self.settings.show_account_on_rich_presence = false;
        }
    }

    pub fn save_all(&mut self) -> Result<Option<EmojiPreset>, String> {
        self.paths
            .ensure_base_dirs()
            .map_err(|e| format!("Failed to prepare base directories: {e}"))?;

        self.settings.locale = self.locale.to_setting().to_string();
        self.settings.save(&self.paths.settings_file)?;
        self.saved_settings = self.settings.clone();

        self.app_state.save(&self.paths.state_file)?;
        self.saved_app_state = self.app_state.clone();

        self.fastflags.save(&self.paths)?;

        let pending_emoji = self.mods.apply_local(&self.paths)?;
        self.shortcuts.apply(&self.paths)?;

        self.refresh_diagnostics();
        self.refresh_cache_stats();
        Ok(pending_emoji)
    }

    pub fn discard_unsaved(&mut self) {
        self.settings = self.saved_settings.clone();
        self.app_state = self.saved_app_state.clone();
        self.locale = Locale::from_setting(&self.settings.locale);
        let _ = self.fastflags.load(&self.paths);
        self.mods = ModsState::detect(&self.paths);
        self.shortcuts = ShortcutsState::detect(&self.paths);
        self.selected_integration_idx = None;
        self.pending_confirm = PendingConfirm::None;
    }

    pub fn mark_emoji_downloaded(&mut self, preset: EmojiPreset) {
        self.mods.emoji = preset;
        self.mods.original_emoji = preset;
        self.emoji_downloading = false;
    }

    fn build_scan_request(&self) -> ScanCacheRequest {
        ScanCacheRequest {
            logs_dir: self.paths.logs.to_string_lossy().into_owned(),
            temp_logs_dir: self.paths.temp_logs.to_string_lossy().into_owned(),
            temp_updates_dir: self.paths.temp_updates.to_string_lossy().into_owned(),
            downloads_dir: self.paths.downloads.to_string_lossy().into_owned(),
            active_log_path: None,
            current_process_path: std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().into_owned()),
        }
    }

    pub fn refresh_cache_stats(&mut self) {
        self.cache_stats = scan_cache(&self.build_scan_request());
    }

    pub fn selected_cache_totals(&self) -> (u64, u64) {
        let mut count = 0u64;
        let mut bytes = 0u64;
        if self.clean_logs {
            count += self.cache_stats.logs_and_temp_count;
            bytes += self.cache_stats.logs_and_temp_bytes;
        }
        if self.clean_downloads {
            count += self.cache_stats.downloads_count;
            bytes += self.cache_stats.downloads_bytes;
        }
        (count, bytes)
    }

    pub fn run_clean_cache(&mut self) -> Result<CleanCacheResult, String> {
        let res = clean_cache(&CleanCacheRequest {
            scan: self.build_scan_request(),
            clean_logs: self.clean_logs,
            clean_downloads: self.clean_downloads,
        });
        self.cache_stats = res.stats.clone();
        Ok(res)
    }

    pub fn run_backup_config(&mut self, output_zip: &Path) -> Result<usize, String> {
        let _ = self.save_all()?;
        let res = backup_config(&BackupConfigRequest {
            output_zip_path: output_zip.to_string_lossy().into_owned(),
            settings_path: Some(self.paths.settings_file.to_string_lossy().into_owned()),
            fastflags_path: Some(self.paths.fastflags_file.to_string_lossy().into_owned()),
            fastflag_profiles_dir: Some(
                self.paths.fastflag_profiles.to_string_lossy().into_owned(),
            ),
        })
        .map_err(|e| format!("Backup failed: {e}"))?;
        Ok(res.files_written)
    }

    pub fn inspect_backup_file(zip_path: &Path) -> Result<InspectBackupResult, String> {
        inspect_backup(zip_path)
            .map_err(|e| format!("Invalid backup archive: {e}"))
    }

    pub fn run_restore_config(&mut self, zip_path: &Path) -> Result<usize, String> {
        let res = restore_backup(&RestoreConfigRequest {
            zip_path: zip_path.to_string_lossy().into_owned(),
            temp_dir: self.paths.temp.to_string_lossy().into_owned(),
            settings_path: self.paths.settings_file.to_string_lossy().into_owned(),
            fastflags_path: self.paths.fastflags_file.to_string_lossy().into_owned(),
            fastflag_profiles_dir: self.paths.fastflag_profiles.to_string_lossy().into_owned(),
        })
        .map_err(|e| format!("Restore failed: {e}"))?;

        let (settings, _) = AppSettings::load(&self.paths.settings_file);
        self.settings = settings.clone();
        self.saved_settings = settings;
        self.locale = Locale::from_setting(&self.settings.locale);

        let _ = self.fastflags.load(&self.paths);
        self.mods = ModsState::detect(&self.paths);
        self.shortcuts = ShortcutsState::detect(&self.paths);
        self.refresh_diagnostics();
        self.refresh_cache_stats();

        Ok(res.files_restored)
    }

    pub fn run_export_data(&self, output_zip: &Path) -> Result<CreateZipResult, String> {
        let mut entries = Vec::new();

        if self.export_config {
            for file in [
                &self.paths.settings_file,
                &self.paths.state_file,
                &self.paths.fastflags_file,
            ] {
                if file.is_file() {
                    if let Some(name) = file.file_name().and_then(|n| n.to_str()) {
                        entries.push(ZipEntrySpec {
                            source_path: file.to_string_lossy().into_owned(),
                            entry_name: format!("Config/{name}"),
                        });
                    }
                }
            }
        }

        if self.export_logs && self.paths.logs.is_dir() {
            if let Ok(read_dir) = fs::read_dir(&self.paths.logs) {
                for entry in read_dir.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                            entries.push(ZipEntrySpec {
                                source_path: path.to_string_lossy().into_owned(),
                                entry_name: format!("Logs/{name}"),
                            });
                        }
                    }
                }
            }
        }

        create_zip(&CreateZipRequest {
            output_path: output_zip.to_string_lossy().into_owned(),
            entries,
            skip_unreadable: true,
        })
        .map_err(|e| format!("Export failed: {e}"))
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}
