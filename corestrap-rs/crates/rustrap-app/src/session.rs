use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use corestrap_activity::{ActivityEvent, ActivitySnapshot, ActivityWatcherHandle, ServerType};
use corestrap_roblox_api::{
    fetch_thumbnails_batch, fetch_universe_details, fetch_user_details, is_valid_machine_address,
    query_server_location, ServerLocationRequest, ThumbnailBatchRequest, ThumbnailRequestItem,
    UniverseDetailsRequest, UserDetailsRequest,
};
use corestrap_rpc::{
    ApplyThumbnailsInput, GamePresenceInput, PresenceManager, RpcContextInput, RpcMessageInput,
};
use tokio::runtime::Runtime;

use crate::config::{AppSettings, CustomIntegration, APP_VERSION};

pub const DISCORD_APPLICATION_ID: &str = "1005469189907173486";

#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub enable_activity_tracking: bool,
    pub use_discord_rich_presence: bool,
    pub hide_rpc_buttons: bool,
    pub show_account_on_rich_presence: bool,
    pub show_server_details: bool,
    pub custom_integrations: Vec<CustomIntegration>,
    pub roblox_logs_dir: Option<PathBuf>,
    pub log_file_override: Option<PathBuf>,
    pub session_log_file: Option<PathBuf>,
    pub monitor_roblox_process: bool,
    pub rpc_endpoint_override: Option<String>,
    pub games_base_url_override: Option<String>,
    pub users_base_url_override: Option<String>,
    pub thumbnails_base_url_override: Option<String>,
    pub ipinfo_base_url_override: Option<String>,
}

impl SessionConfig {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            enable_activity_tracking: settings.enable_activity_tracking,
            use_discord_rich_presence: settings.use_discord_rich_presence,
            hide_rpc_buttons: settings.hide_rpc_buttons,
            show_account_on_rich_presence: settings.show_account_on_rich_presence,
            show_server_details: settings.show_server_details,
            custom_integrations: settings.custom_integrations.clone(),
            roblox_logs_dir: default_roblox_logs_dir(),
            log_file_override: None,
            session_log_file: None,
            monitor_roblox_process: false,
            rpc_endpoint_override: None,
            games_base_url_override: None,
            users_base_url_override: None,
            thumbnails_base_url_override: None,
            ipinfo_base_url_override: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    Started {
        custom_launched: usize,
        rpc_connected: bool,
    },
    InGame {
        place_id: i64,
        universe_id: i64,
        game_name: String,
        creator_name: String,
        server_type: String,
        server_location: Option<String>,
    },
    ServerLocationUpdated(String),
    LeftGame,
    Ended,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveSessionInfo {
    pub running: bool,
    pub custom_launched: usize,
    pub rpc_connected: bool,
    pub in_game: bool,
    pub place_id: i64,
    pub game_name: String,
    pub creator_name: String,
    pub server_type: String,
    pub server_location: Option<String>,
}

impl ActiveSessionInfo {
    pub fn tray_tooltip(&self) -> String {
        if !self.running {
            return "Rustrap".to_string();
        }
        if self.in_game && !self.game_name.is_empty() {
            if let Some(ref loc) = self.server_location {
                format!("Rustrap - {} ({})", self.game_name, loc)
            } else {
                format!("Rustrap - {}", self.game_name)
            }
        } else {
            "Rustrap - Roblox running".to_string()
        }
    }
}

pub struct SessionHandle {
    stop_flag: Arc<AtomicBool>,
    rx: Receiver<SessionEvent>,
}

impl SessionHandle {
    pub fn start(
        rt: Arc<Runtime>,
        client: Arc<reqwest::Client>,
        config: SessionConfig,
        roblox_child: Option<Child>,
        on_event: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::start_with_hooks(
            rt,
            client,
            config,
            roblox_child,
            Arc::new(AtomicBool::new(false)),
            on_event,
            Arc::new(|| {}),
        )
    }

    pub fn start_with_hooks(
        rt: Arc<Runtime>,
        client: Arc<reqwest::Client>,
        config: SessionConfig,
        roblox_child: Option<Child>,
        stop_flag: Arc<AtomicBool>,
        on_event: Arc<dyn Fn() + Send + Sync>,
        on_ended: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let stop_worker = Arc::clone(&stop_flag);
        let (tx, rx) = mpsc::channel();

        std::thread::Builder::new()
            .name("rustrap-session".to_string())
            .spawn(move || {
                run_session_loop(
                    rt,
                    client,
                    config,
                    roblox_child,
                    stop_worker,
                    tx,
                    on_event,
                    on_ended,
                );
            })
            .ok();

        Self { stop_flag, rx }
    }

    pub fn try_recv(&self) -> Option<SessionEvent> {
        self.rx.try_recv().ok()
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn default_roblox_logs_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Roblox").join("logs"))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn server_type_str(st: ServerType) -> &'static str {
    match st {
        ServerType::Public => "Public",
        ServerType::Private => "Private",
        ServerType::Reserved => "Reserved",
    }
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Splits a command-line argument string into tokens, respecting double quotes.
pub fn split_launch_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for ch in raw.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// Launches all configured custom integrations and returns `(launched_count, auto_close_children)`.
pub fn launch_custom_integrations(integrations: &[CustomIntegration]) -> (usize, Vec<Child>) {
    let mut launched = 0usize;
    let mut auto_close_children = Vec::new();

    for item in integrations {
        let loc = item.location.trim();
        if loc.is_empty() {
            continue;
        }
        let mut cmd = Command::new(loc);
        let parsed_args = split_launch_args(&item.launch_args);
        if !parsed_args.is_empty() {
            cmd.args(&parsed_args);
        }
        if let Ok(child) = cmd.spawn() {
            launched += 1;
            if item.auto_close {
                auto_close_children.push(child);
            }
        }
    }

    (launched, auto_close_children)
}

/// Returns `true` if any `RobloxPlayerBeta.exe` process is currently running on Windows.
#[cfg(windows)]
pub fn is_roblox_player_running() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return false;
        }

        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;

        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("RobloxPlayerBeta.exe") {
                    found = true;
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }

        CloseHandle(snapshot);
        found
    }
}

#[cfg(not(windows))]
pub fn is_roblox_player_running() -> bool {
    false
}

fn write_session_log(log_file: Option<&Path>, line: &str) {
    let Some(path) = log_file else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{}] {line}", unix_now_secs());
    }
}

fn emit_session(tx: &Sender<SessionEvent>, on_event: &Arc<dyn Fn() + Send + Sync>, ev: SessionEvent) {
    let _ = tx.send(ev);
    on_event();
}

#[allow(clippy::too_many_arguments)]
fn run_session_loop(
    rt: Arc<Runtime>,
    client: Arc<reqwest::Client>,
    config: SessionConfig,
    mut roblox_child: Option<Child>,
    stop_flag: Arc<AtomicBool>,
    tx: Sender<SessionEvent>,
    on_event: Arc<dyn Fn() + Send + Sync>,
    on_ended: Arc<dyn Fn() + Send + Sync>,
) {
    let user_agent = format!("Rustrap/{APP_VERSION}");
    let log_path = config.session_log_file.as_deref();
    write_session_log(
        log_path,
        &format!(
            "Session started (activity={}, rpc={}, server_details={}, logs_dir={:?})",
            config.enable_activity_tracking,
            config.use_discord_rich_presence,
            config.show_server_details,
            config.roblox_logs_dir
        ),
    );

    // 1. Launch custom integrations
    let (custom_launched, mut auto_close_children) =
        launch_custom_integrations(&config.custom_integrations);

    // 2. Initialize Discord Rich Presence if enabled
    let mut presence: Option<PresenceManager> = if config.enable_activity_tracking
        && config.use_discord_rich_presence
    {
        let mut mgr = PresenceManager::new(
            DISCORD_APPLICATION_ID,
            config.rpc_endpoint_override.clone(),
        );
        match mgr.connect() {
            Ok(()) => write_session_log(log_path, "Discord RPC initial connect succeeded"),
            Err(e) => write_session_log(
                log_path,
                &format!("Discord RPC initial connect deferred ({e})"),
            ),
        }
        Some(mgr)
    } else {
        None
    };

    let rpc_connected = presence
        .as_ref()
        .map(|p| p.get_state().connected)
        .unwrap_or(false);

    emit_session(
        &tx,
        &on_event,
        SessionEvent::Started {
            custom_launched,
            rpc_connected,
        },
    );

    // 3. Start Activity Watcher if enabled
    let (act_tx, act_rx) = mpsc::channel::<ActivityEvent>();
    let mut watcher: Option<ActivityWatcherHandle> = None;

    if config.enable_activity_tracking {
        let log_file = config
            .log_file_override
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        let log_dir = config
            .roblox_logs_dir
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());

        if log_file.is_some() || log_dir.is_some() {
            let mut handle = ActivityWatcherHandle::new(log_file, log_dir);
            let cb_tx = act_tx.clone();
            if handle
                .start(move |ev| {
                    let _ = cb_tx.send(ev);
                })
                .is_ok()
            {
                watcher = Some(handle);
            }
        }
    }

    let mut current_snapshot: Option<ActivitySnapshot> = None;
    let started_at = Instant::now();
    let had_child = roblox_child.is_some();
    let mut child_exited = false;
    let mut last_proc_check = Instant::now();
    let mut last_rpc_retry = Instant::now();

    // 4. Main session monitoring loop
    while !stop_flag.load(Ordering::SeqCst) {
        // Check if Roblox process exited.
        // On Windows, RobloxPlayerBeta.exe frequently spawns a real child process
        // and exits the initial launcher process (Hyperion/Byfron or Desktop App),
        // so we also check for ANY running RobloxPlayerBeta.exe after a startup grace window.
        if let Some(ref mut child) = roblox_child {
            match child.try_wait() {
                Ok(Some(_status)) => {
                    child_exited = true;
                    roblox_child = None;
                    write_session_log(
                        log_path,
                        "Initial spawned Roblox process exited; monitoring RobloxPlayerBeta.exe processes",
                    );
                }
                Ok(None) => {}
                Err(_) => {
                    child_exited = true;
                    roblox_child = None;
                }
            }
        }

        let should_poll_process =
            (had_child && child_exited) || (!had_child && config.monitor_roblox_process);
        if should_poll_process
            && started_at.elapsed() >= Duration::from_secs(15)
            && last_proc_check.elapsed() >= Duration::from_secs(2)
        {
            last_proc_check = Instant::now();
            if !is_roblox_player_running() {
                write_session_log(
                    log_path,
                    "No RobloxPlayerBeta.exe process running; ending session",
                );
                break;
            }
        }

        // Drain activity events
        while let Ok(ev) = act_rx.try_recv() {
            match ev {
                ActivityEvent::LogOpen { log_location } => {
                    write_session_log(log_path, &format!("ActivityWatcher opened log: {log_location}"));
                }
                ActivityEvent::GameJoining { data } => {
                    write_session_log(
                        log_path,
                        &format!("GameJoining place={} job={}", data.place_id, data.job_id),
                    );
                }
                ActivityEvent::GameJoin { data } => {
                    write_session_log(
                        log_path,
                        &format!(
                            "GameJoin place={} universe={} user={} ip={}",
                            data.place_id, data.universe_id, data.user_id, data.machine_address
                        ),
                    );
                    current_snapshot = Some(data.clone());
                    handle_game_join(
                        &rt,
                        &client,
                        &config,
                        &user_agent,
                        &data,
                        presence.as_mut(),
                        &tx,
                        &on_event,
                    );
                }
                ActivityEvent::ServerUdmuxUpdated {
                    machine_address,
                    data,
                } => {
                    current_snapshot = Some(data);
                    if config.show_server_details && is_valid_machine_address(&machine_address) {
                        let req = ServerLocationRequest {
                            ip_address: machine_address,
                            base_url: config.ipinfo_base_url_override.clone(),
                            user_agent: Some(user_agent.clone()),
                            timeout_secs: Some(10),
                        };
                        if let Ok(res) = rt.block_on(query_server_location(&client, &req)) {
                            emit_session(
                                &tx,
                                &on_event,
                                SessionEvent::ServerLocationUpdated(res.location),
                            );
                        }
                    }
                }
                ActivityEvent::RpcMessage {
                    command,
                    data,
                    launch_data_updated,
                } => {
                    if let Some(ref mut snap) = current_snapshot {
                        if let Some(ref ld) = launch_data_updated {
                            snap.rpc_launch_data = ld.clone();
                        }
                    }
                    if let Some(ref mut mgr) = presence {
                        let snap = current_snapshot.clone().unwrap_or_default();
                        let invite_deeplink = build_invite_deeplink(&snap);
                        let rpc_ctx = RpcContextInput {
                            show_account_on_rpc: config.show_account_on_rich_presence,
                            hide_rpc_buttons: config.hide_rpc_buttons,
                            server_type: server_type_str(snap.server_type).to_string(),
                            place_id: snap.place_id,
                            rpc_launch_data: snap.rpc_launch_data.clone(),
                            invite_deeplink,
                            implicit_update: true,
                        };
                        let res = mgr.process_rpc_message(&RpcMessageInput { command, data }, &rpc_ctx);
                        if res.fetch_small_asset_id.is_some() || res.fetch_large_asset_id.is_some()
                        {
                            fetch_and_apply_rpc_thumbnails(
                                &rt,
                                &client,
                                &config,
                                &user_agent,
                                mgr,
                                res.fetch_small_asset_id,
                                res.fetch_large_asset_id,
                            );
                        }
                    }
                }
                ActivityEvent::GameLeave { .. } | ActivityEvent::AppClose { .. } => {
                    if current_snapshot.take().is_some() {
                        write_session_log(log_path, "GameLeave / AppClose received; clearing Discord RPC");
                        if let Some(ref mut mgr) = presence {
                            let _ = mgr.clear_game();
                        }
                        emit_session(&tx, &on_event, SessionEvent::LeftGame);
                    }
                }
                ActivityEvent::LogEntry { .. } => {}
            }
        }

        // Periodically retry Discord IPC if Discord wasn't running at launch (or restarted),
        // and immediately re-push the active game presence when reconnected.
        if last_rpc_retry.elapsed() >= Duration::from_secs(10) {
            last_rpc_retry = Instant::now();
            if let Some(ref mut mgr) = presence {
                if !mgr.get_state().connected && mgr.connect().is_ok() {
                    write_session_log(log_path, "Discord RPC reconnected");
                    if current_snapshot.is_some() {
                        let updated = mgr.update_presence();
                        write_session_log(
                            log_path,
                            &format!("Discord RPC re-pushed active game presence updated={updated}"),
                        );
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(150));
    }

    // 5. Cleanup on Roblox exit or stop
    write_session_log(log_path, "Session ending; cleaning up watcher, RPC, and auto-close apps");
    if let Some(mut w) = watcher {
        w.stop();
    }
    if let Some(ref mut mgr) = presence {
        let _ = mgr.clear_game();
    }
    for mut child in auto_close_children.drain(..) {
        let _ = child.kill();
        let _ = child.wait();
    }

    emit_session(&tx, &on_event, SessionEvent::Ended);
    on_ended();
}

fn build_invite_deeplink(snap: &ActivitySnapshot) -> String {
    if snap.place_id <= 0 || snap.job_id.is_empty() {
        return String::new();
    }
    if !snap.rpc_launch_data.is_empty() {
        format!(
            "roblox://experiences/start?placeId={}&gameInstanceId={}&launchData={}",
            snap.place_id, snap.job_id, snap.rpc_launch_data
        )
    } else {
        format!(
            "roblox://experiences/start?placeId={}&gameInstanceId={}",
            snap.place_id, snap.job_id
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_game_join(
    rt: &Arc<Runtime>,
    client: &Arc<reqwest::Client>,
    config: &SessionConfig,
    user_agent: &str,
    snap: &ActivitySnapshot,
    presence: Option<&mut PresenceManager>,
    tx: &Sender<SessionEvent>,
    on_event: &Arc<dyn Fn() + Send + Sync>,
) {
    let log_path = config.session_log_file.as_deref();
    let mut game_name = format!("Place {}", snap.place_id);
    let mut creator_name = "Roblox".to_string();
    let mut creator_verified = false;
    let mut large_image_url = String::new();

    if snap.universe_id > 0 {
        let req = UniverseDetailsRequest {
            universe_ids: vec![snap.universe_id],
            games_base_url: config.games_base_url_override.clone(),
            thumbnails_base_url: config.thumbnails_base_url_override.clone(),
            icon_size: None,
            user_agent: Some(user_agent.to_string()),
            timeout_secs: Some(12),
        };
        match rt.block_on(fetch_universe_details(client, &req)) {
            Ok(entries) => {
                if let Some(entry) = entries.into_iter().next() {
                    if !entry.data.name.is_empty() {
                        game_name = entry.data.name;
                    }
                    if !entry.data.creator.name.is_empty() {
                        creator_name = entry.data.creator.name;
                    }
                    creator_verified = entry.data.creator.has_verified_badge;
                    if let Some(url) = entry.thumbnail.image_url {
                        large_image_url = url;
                    }
                    write_session_log(
                        log_path,
                        &format!("UniverseDetails resolved: '{}' by {}", game_name, creator_name),
                    );
                }
            }
            Err(err) => {
                write_session_log(log_path, &format!("UniverseDetails fetch failed: {err}"));
            }
        }
    }

    let mut small_image_key = "roblox".to_string();
    let mut small_image_text = "Roblox".to_string();

    if config.show_account_on_rich_presence && snap.user_id > 0 {
        let req = UserDetailsRequest {
            user_id: snap.user_id,
            users_base_url: config.users_base_url_override.clone(),
            thumbnails_base_url: config.thumbnails_base_url_override.clone(),
            avatar_size: None,
            user_agent: Some(user_agent.to_string()),
            timeout_secs: Some(10),
        };
        if let Ok(user) = rt.block_on(fetch_user_details(client, &req)) {
            if let Some(url) = user.thumbnail.image_url {
                if !url.is_empty() {
                    small_image_key = url;
                }
            }
            if !user.data.name.is_empty() {
                small_image_text = format!("Playing as {}", user.data.name);
            }
        }
    }

    let server_location = if config.show_server_details && snap.machine_address_valid() {
        let req = ServerLocationRequest {
            ip_address: snap.machine_address.clone(),
            base_url: config.ipinfo_base_url_override.clone(),
            user_agent: Some(user_agent.to_string()),
            timeout_secs: Some(10),
        };
        rt.block_on(query_server_location(client, &req))
            .ok()
            .map(|r| r.location)
    } else {
        None
    };

    let st_str = server_type_str(snap.server_type).to_string();

    if let Some(mgr) = presence {
        let time_started_unix = snap
            .root_time_joined_ms
            .or(snap.time_joined_ms)
            .map(|ms| ms / 1000)
            .unwrap_or_else(unix_now_secs);

        let input = GamePresenceInput {
            place_id: snap.place_id,
            universe_name: game_name.clone(),
            creator_name: creator_name.clone(),
            creator_verified,
            server_type: st_str.clone(),
            time_started_unix,
            large_image_url,
            small_image_key,
            small_image_text,
            hide_rpc_buttons: config.hide_rpc_buttons,
            show_account_on_rpc: config.show_account_on_rich_presence,
            rpc_launch_data: snap.rpc_launch_data.clone(),
            invite_deeplink: build_invite_deeplink(snap),
        };
        let mut res = mgr.set_game(&input);
        if !res.updated {
            let _ = mgr.connect();
            res = mgr.set_game(&input);
        }
        write_session_log(
            log_path,
            &format!("Discord RPC set_game('{}') updated={}", game_name, res.updated),
        );
    }

    emit_session(
        tx,
        on_event,
        SessionEvent::InGame {
            place_id: snap.place_id,
            universe_id: snap.universe_id,
            game_name,
            creator_name,
            server_type: st_str,
            server_location,
        },
    );
}

fn fetch_and_apply_rpc_thumbnails(
    rt: &Arc<Runtime>,
    client: &Arc<reqwest::Client>,
    config: &SessionConfig,
    user_agent: &str,
    mgr: &mut PresenceManager,
    small_id: Option<u64>,
    large_id: Option<u64>,
) {
    let mut requests = Vec::new();
    if let Some(id) = small_id {
        requests.push(ThumbnailRequestItem {
            target_id: id,
            thumb_type: "Asset".to_string(),
            size: "512x512".to_string(),
            format: "Png".to_string(),
            is_circular: false,
        });
    }
    if let Some(id) = large_id {
        requests.push(ThumbnailRequestItem {
            target_id: id,
            thumb_type: "Asset".to_string(),
            size: "512x512".to_string(),
            format: "Png".to_string(),
            is_circular: false,
        });
    }
    if requests.is_empty() {
        return;
    }

    let batch_url = config
        .thumbnails_base_url_override
        .as_ref()
        .map(|b| format!("{}/v1/batch", b.trim_end_matches('/')));

    let req = ThumbnailBatchRequest {
        requests,
        batch_url,
        pending_retries: Some(3),
        retry_delay_ms: Some(300),
        http_retries: Some(2),
        user_agent: Some(user_agent.to_string()),
        timeout_secs: Some(10),
    };

    if let Ok(res) = rt.block_on(fetch_thumbnails_batch(client, &req, None)) {
        let mut idx = 0usize;
        let small_url = if small_id.is_some() {
            let u = res.urls.get(idx).cloned().flatten();
            idx += 1;
            u
        } else {
            None
        };
        let large_url = if large_id.is_some() {
            res.urls.get(idx).cloned().flatten()
        } else {
            None
        };
        mgr.apply_thumbnails(&ApplyThumbnailsInput {
            small_id,
            small_url,
            large_id,
            large_url,
            implicit_update: true,
        });
    }
}
