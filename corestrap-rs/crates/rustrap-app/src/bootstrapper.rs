use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use corestrap_deployment::{
    fetch_client_version, fetch_package_manifest, probe_optimal_mirror, ClientVersionRequest,
    FetchManifestRequest, ManifestPackage, MirrorCandidate, ProbeMirrorsRequest, DEFAULT_CHANNEL,
};
use corestrap_downloader::{
    download_package, download_packages_batch, extract_package, CancelToken, DownloadRequest,
    ExtractRequest,
};
use corestrap_files::{sync_mods, SyncModsRequest};
use serde_json::Value;

use crate::config::{AppState, DistributionState, APP_VERSION};
use crate::paths::{AppPaths, PLAYER_EXE_NAME, STUDIO_EXE_NAME};

const APP_SETTINGS_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\
<Settings>\r\n\
\t<ContentFolder>content</ContentFolder>\r\n\
\t<BaseUrl>http://www.roblox.com</BaseUrl>\r\n\
</Settings>\r\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchTarget {
    Player,
    Studio,
}

impl LaunchTarget {
    pub fn binary_type(self) -> &'static str {
        match self {
            LaunchTarget::Player => "WindowsPlayer",
            LaunchTarget::Studio => "WindowsStudio64",
        }
    }

    pub fn product_name(self) -> &'static str {
        match self {
            LaunchTarget::Player => "Roblox Player",
            LaunchTarget::Studio => "Roblox Studio",
        }
    }

    pub fn exe_name(self) -> &'static str {
        match self {
            LaunchTarget::Player => PLAYER_EXE_NAME,
            LaunchTarget::Studio => STUDIO_EXE_NAME,
        }
    }

    pub fn state_file(self, paths: &AppPaths) -> PathBuf {
        match self {
            LaunchTarget::Player => paths.player_state_file(),
            LaunchTarget::Studio => paths.studio_state_file(),
        }
    }

    /// Exact package-to-directory map matching Bloxstrap's CommonAppData + Player/Studio data.
    pub fn package_directory_map(self) -> HashMap<String, String> {
        let mut map = HashMap::from([
            ("Libraries.zip".into(), "".into()),
            ("redist.zip".into(), "".into()),
            ("shaders.zip".into(), "shaders\\".into()),
            ("ssl.zip".into(), "ssl\\".into()),
            ("WebView2.zip".into(), "".into()),
            (
                "WebView2RuntimeInstaller.zip".into(),
                "WebView2RuntimeInstaller\\".into(),
            ),
            ("content-avatar.zip".into(), "content\\avatar\\".into()),
            ("content-configs.zip".into(), "content\\configs\\".into()),
            ("content-fonts.zip".into(), "content\\fonts\\".into()),
            ("content-sky.zip".into(), "content\\sky\\".into()),
            ("content-sounds.zip".into(), "content\\sounds\\".into()),
            ("content-textures2.zip".into(), "content\\textures\\".into()),
            ("content-models.zip".into(), "content\\models\\".into()),
            (
                "content-textures3.zip".into(),
                "PlatformContent\\pc\\textures\\".into(),
            ),
            (
                "content-terrain.zip".into(),
                "PlatformContent\\pc\\terrain\\".into(),
            ),
            (
                "content-platform-fonts.zip".into(),
                "PlatformContent\\pc\\fonts\\".into(),
            ),
            (
                "content-platform-dictionaries.zip".into(),
                "PlatformContent\\pc\\shared_compression_dictionaries\\".into(),
            ),
            (
                "extracontent-luapackages.zip".into(),
                "ExtraContent\\LuaPackages\\".into(),
            ),
            (
                "extracontent-translations.zip".into(),
                "ExtraContent\\translations\\".into(),
            ),
            (
                "extracontent-models.zip".into(),
                "ExtraContent\\models\\".into(),
            ),
            (
                "extracontent-textures.zip".into(),
                "ExtraContent\\textures\\".into(),
            ),
            (
                "extracontent-places.zip".into(),
                "ExtraContent\\places\\".into(),
            ),
        ]);

        match self {
            LaunchTarget::Player => {
                map.insert("RobloxApp.zip".into(), "".into());
            }
            LaunchTarget::Studio => {
                map.extend([
                    ("RobloxStudio.zip".into(), "".into()),
                    ("LibrariesQt5.zip".into(), "".into()),
                    (
                        "content-studio_svg_textures.zip".into(),
                        "content\\studio_svg_textures\\".into(),
                    ),
                    (
                        "content-qt_translations.zip".into(),
                        "content\\qt_translations\\".into(),
                    ),
                    (
                        "content-api-docs.zip".into(),
                        "content\\api_docs\\".into(),
                    ),
                    (
                        "extracontent-scripts.zip".into(),
                        "ExtraContent\\scripts\\".into(),
                    ),
                    (
                        "studiocontent-models.zip".into(),
                        "StudioContent\\models\\".into(),
                    ),
                    (
                        "studiocontent-textures.zip".into(),
                        "StudioContent\\textures\\".into(),
                    ),
                    ("BuiltInPlugins.zip".into(), "BuiltInPlugins\\".into()),
                    (
                        "BuiltInStandalonePlugins.zip".into(),
                        "BuiltInStandalonePlugins\\".into(),
                    ),
                    ("ApplicationConfig.zip".into(), "ApplicationConfig\\".into()),
                    ("Plugins.zip".into(), "Plugins\\".into()),
                    ("Qml.zip".into(), "Qml\\".into()),
                    ("StudioFonts.zip".into(), "StudioFonts\\".into()),
                    ("RibbonConfig.zip".into(), "RibbonConfig\\".into()),
                ]);
            }
        }

        map
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootstrapPhase {
    Connecting,
    CheckingVersion,
    Downloading,
    Extracting,
    ApplyingMods,
    Launching,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone)]
pub enum BootstrapEvent {
    Stage {
        phase: BootstrapPhase,
        message: String,
        indeterminate: bool,
    },
    Progress {
        downloaded_bytes: u64,
        total_bytes: u64,
    },
    Log(String),
    Finished {
        version_guid: String,
        exe_path: PathBuf,
        launched: bool,
        skipped_upgrade: bool,
        spawned_child: Option<Arc<std::sync::Mutex<Option<std::process::Child>>>>,
    },
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct BootstrapperConfig {
    pub target: LaunchTarget,
    pub paths: AppPaths,
    pub force_reinstall: bool,
    pub use_fastflag_manager: bool,
    pub launch_args: Vec<String>,
    pub spawn_process: bool,
    pub mirrors_override: Option<Vec<MirrorCandidate>>,
    pub expected_version_studio_override: Option<String>,
    pub client_settings_primary_override: Option<String>,
    pub client_settings_fallback_override: Option<String>,
}

impl BootstrapperConfig {
    pub fn new(
        target: LaunchTarget,
        paths: AppPaths,
        force_reinstall: bool,
        use_fastflag_manager: bool,
        launch_args: Vec<String>,
    ) -> Self {
        Self {
            target,
            paths,
            force_reinstall,
            use_fastflag_manager,
            launch_args,
            spawn_process: true,
            mirrors_override: None,
            expected_version_studio_override: None,
            client_settings_primary_override: None,
            client_settings_fallback_override: None,
        }
    }
}

fn emit(tx: &Sender<BootstrapEvent>, ev: BootstrapEvent) {
    let _ = tx.send(ev);
}

fn emit_log(tx: &Sender<BootstrapEvent>, msg: impl Into<String>) {
    emit(tx, BootstrapEvent::Log(msg.into()));
}

fn emit_stage(
    tx: &Sender<BootstrapEvent>,
    phase: BootstrapPhase,
    msg: impl Into<String>,
    indeterminate: bool,
) {
    emit(
        tx,
        BootstrapEvent::Stage {
            phase,
            message: msg.into(),
            indeterminate,
        },
    );
}

fn join_relative_subpath(root: &Path, sub: &str) -> PathBuf {
    let normalized = sub.replace('\\', "/");
    let trimmed = normalized.trim_matches('/');
    if trimmed.is_empty() {
        root.to_path_buf()
    } else {
        root.join(trimmed)
    }
}

pub async fn run_bootstrapper(
    client: Arc<reqwest::Client>,
    cfg: BootstrapperConfig,
    cancel: CancelToken,
    tx: Sender<BootstrapEvent>,
    on_event: Arc<dyn Fn() + Send + Sync>,
) {
    let notify = || on_event();
    let res = run_bootstrapper_inner(client, &cfg, &cancel, &tx, &notify).await;

    match res {
        Ok((version_guid, exe_path, launched, skipped_upgrade, spawned_child)) => {
            emit(
                &tx,
                BootstrapEvent::Finished {
                    version_guid,
                    exe_path,
                    launched,
                    skipped_upgrade,
                    spawned_child,
                },
            );
        }
        Err(BootstrapRunError::Cancelled) => {
            emit(&tx, BootstrapEvent::Cancelled);
        }
        Err(BootstrapRunError::Failed(msg)) => {
            emit_log(&tx, format!("ERROR: {msg}"));
            emit(&tx, BootstrapEvent::Failed(msg));
        }
    }
    notify();
}

enum BootstrapRunError {
    Cancelled,
    Failed(String),
}

async fn run_bootstrapper_inner(
    client: Arc<reqwest::Client>,
    cfg: &BootstrapperConfig,
    cancel: &CancelToken,
    tx: &Sender<BootstrapEvent>,
    notify: &dyn Fn(),
) -> Result<
    (
        String,
        PathBuf,
        bool,
        bool,
        Option<Arc<std::sync::Mutex<Option<std::process::Child>>>>,
    ),
    BootstrapRunError,
> {
    let user_agent = format!("Rustrap/{APP_VERSION}");
    let product = cfg.target.product_name();
    let state_path = cfg.target.state_file(&cfg.paths);
    let (mut dist_state, _) = DistributionState::load(&state_path);
    let pkg_dir_map = cfg.target.package_directory_map();

    cfg.paths
        .ensure_base_dirs()
        .map_err(|e| BootstrapRunError::Failed(format!("Failed to prepare base folders: {e}")))?;
    fs::create_dir_all(&cfg.paths.downloads)
        .map_err(|e| BootstrapRunError::Failed(format!("Failed to create Downloads dir: {e}")))?;
    fs::create_dir_all(&cfg.paths.versions)
        .map_err(|e| BootstrapRunError::Failed(format!("Failed to create Versions dir: {e}")))?;

    let existing_exe = if !dist_state.version_guid.is_empty() {
        let p = cfg
            .paths
            .versions
            .join(&dist_state.version_guid)
            .join(cfg.target.exe_name());
        if p.is_file() {
            Some(p)
        } else {
            None
        }
    } else {
        None
    };

    let must_upgrade = cfg.force_reinstall || existing_exe.is_none();

    if cancel.is_cancelled() {
        return Err(BootstrapRunError::Cancelled);
    }

    // 1. Probe optimal CDN mirror
    emit_stage(
        tx,
        BootstrapPhase::Connecting,
        format!("Connecting to Roblox CDN for {product}..."),
        true,
    );
    notify();

    let mirror_res = probe_optimal_mirror(
        &client,
        &ProbeMirrorsRequest {
            mirrors: cfg.mirrors_override.clone(),
            expected_version_studio: cfg.expected_version_studio_override.clone(),
            user_agent: Some(user_agent.clone()),
            per_request_timeout_secs: Some(25),
        },
    )
    .await;

    let mirror_base = match mirror_res {
        Ok(res) => {
            for line in res.logs {
                emit_log(tx, line);
            }
            emit_log(tx, format!("Selected CDN mirror: {}", res.base_url));
            Some(res.base_url)
        }
        Err(err) => {
            if !must_upgrade {
                emit_log(
                    tx,
                    format!("Offline/CDN unreachable ({err}); launching existing local install."),
                );
                None
            } else {
                return Err(BootstrapRunError::Failed(format!(
                    "Unable to connect to Roblox CDN: {err}"
                )));
            }
        }
    };

    if cancel.is_cancelled() {
        return Err(BootstrapRunError::Cancelled);
    }

    // 2. Fetch latest version GUID
    let mut latest_guid = dist_state.version_guid.clone();
    let mut manifest_packages: Vec<ManifestPackage> = Vec::new();
    let mut skipped_upgrade = true;

    if let Some(ref base_url) = mirror_base {
        emit_stage(
            tx,
            BootstrapPhase::CheckingVersion,
            format!("Checking latest {product} version..."),
            true,
        );
        notify();

        let ver_res = fetch_client_version(
            &client,
            &ClientVersionRequest {
                binary_type: cfg.target.binary_type().to_string(),
                channel: DEFAULT_CHANNEL.to_string(),
                primary_base_url: cfg.client_settings_primary_override.clone(),
                fallback_base_url: cfg.client_settings_fallback_override.clone(),
                user_agent: Some(user_agent.clone()),
                timeout_secs: Some(25),
            },
        )
        .await;

        match ver_res {
            Ok(ver) => {
                for line in ver.logs {
                    emit_log(tx, line);
                }
                emit_log(
                    tx,
                    format!(
                        "Latest {product}: {} (version {})",
                        ver.client_version_upload, ver.version
                    ),
                );
                latest_guid = ver.client_version_upload;
            }
            Err(err) => {
                if !must_upgrade {
                    emit_log(
                        tx,
                        format!("Version check failed ({err}); continuing with installed version."),
                    );
                } else {
                    return Err(BootstrapRunError::Failed(format!(
                        "Failed to query latest {product} version: {err}"
                    )));
                }
            }
        }

        if cancel.is_cancelled() {
            return Err(BootstrapRunError::Cancelled);
        }

        let version_dir = cfg.paths.versions.join(&latest_guid);
        let target_exe = version_dir.join(cfg.target.exe_name());
        let needs_install =
            cfg.force_reinstall || dist_state.version_guid != latest_guid || !target_exe.is_file();

        // Always fetch package manifest when online if installing OR if mods may need restoring
        let manifest_url = format!("{base_url}/{latest_guid}-rbxPkgManifest.txt");
        if needs_install || !dist_state.mod_manifest.is_empty() {
            match fetch_package_manifest(
                &client,
                &FetchManifestRequest {
                    url: manifest_url.clone(),
                    user_agent: Some(user_agent.clone()),
                    timeout_secs: Some(25),
                },
            )
            .await
            {
                Ok(pkgs) => {
                    emit_log(
                        tx,
                        format!("Loaded package manifest ({} packages)", pkgs.len()),
                    );
                    manifest_packages = pkgs;
                }
                Err(err) if needs_install => {
                    return Err(BootstrapRunError::Failed(format!(
                        "Failed to fetch package manifest: {err}"
                    )));
                }
                Err(err) => {
                    emit_log(
                        tx,
                        format!("Warning: could not fetch package manifest for mod restore: {err}"),
                    );
                }
            }
        }

        if needs_install {
            skipped_upgrade = false;

            if cancel.is_cancelled() {
                return Err(BootstrapRunError::Cancelled);
            }

            // Clean target version dir for a fresh install
            if version_dir.exists() {
                let _ = fs::remove_dir_all(&version_dir);
            }
            fs::create_dir_all(&version_dir).map_err(|e| {
                BootstrapRunError::Failed(format!("Failed to create version directory: {e}"))
            })?;

            let total_packed: u64 = manifest_packages
                .iter()
                .map(|p| p.packed_size.max(0) as u64)
                .sum();

            emit_stage(
                tx,
                BootstrapPhase::Downloading,
                if dist_state.version_guid.is_empty() {
                    format!("Installing {product}...")
                } else {
                    format!("Upgrading {product}...")
                },
                total_packed == 0,
            );
            emit(
                tx,
                BootstrapEvent::Progress {
                    downloaded_bytes: 0,
                    total_bytes: total_packed,
                },
            );
            notify();

            let roblox_cache_root = cfg.paths.roblox_downloads_cache();
            let requests: Vec<DownloadRequest> = manifest_packages
                .iter()
                .map(|pkg| DownloadRequest {
                    url: format!("{base_url}/{latest_guid}-{}", pkg.name),
                    download_path: cfg
                        .paths
                        .downloads
                        .join(&pkg.signature)
                        .to_string_lossy()
                        .into_owned(),
                    roblox_cache_path: roblox_cache_root
                        .as_ref()
                        .map(|r| r.join(&pkg.signature).to_string_lossy().into_owned()),
                    expected_md5: pkg.signature.clone(),
                    packed_size: pkg.packed_size.max(0) as u64,
                    max_retries: 5,
                    http_fallback: true,
                })
                .collect();

            let tx_prog = tx.clone();
            let notify_prog_tx = tx.clone();
            let _ = notify_prog_tx;
            let dl_res = download_packages_batch(
                Arc::clone(&client),
                requests,
                4,
                Some(cancel.clone()),
                Some(move |_delta: i64, total_downloaded: u64| {
                    let _ = tx_prog.send(BootstrapEvent::Progress {
                        downloaded_bytes: total_downloaded,
                        total_bytes: total_packed,
                    });
                }),
            )
            .await;

            if cancel.is_cancelled() {
                let _ = fs::remove_dir_all(&version_dir);
                return Err(BootstrapRunError::Cancelled);
            }

            let results = dl_res.map_err(|e| {
                let _ = fs::remove_dir_all(&version_dir);
                if e.code() == "cancelled" {
                    BootstrapRunError::Cancelled
                } else {
                    BootstrapRunError::Failed(format!("Download failed: {e}"))
                }
            })?;

            emit_log(
                tx,
                format!("Downloaded/verified {} packages.", results.len()),
            );

            // 3. Extract packages
            emit_stage(
                tx,
                BootstrapPhase::Extracting,
                format!("Configuring {product}..."),
                true,
            );
            notify();

            for pkg in &manifest_packages {
                if cancel.is_cancelled() {
                    let _ = fs::remove_dir_all(&version_dir);
                    return Err(BootstrapRunError::Cancelled);
                }
                if pkg.name == "WebView2RuntimeInstaller.zip" {
                    continue;
                }
                let Some(sub_dir) = pkg_dir_map.get(&pkg.name) else {
                    emit_log(
                        tx,
                        format!("Skipping unmapped package '{}'", pkg.name),
                    );
                    continue;
                };

                let dest = join_relative_subpath(&version_dir, sub_dir);
                let zip_path = cfg.paths.downloads.join(&pkg.signature);
                let req = ExtractRequest {
                    zip_path: zip_path.to_string_lossy().into_owned(),
                    dest_dir: dest.to_string_lossy().into_owned(),
                    files: None,
                    ignore_ttf_errors: true,
                };

                let extract_res = tokio::task::spawn_blocking({
                    let cancel_c = cancel.clone();
                    move || extract_package(&req, Some(&cancel_c))
                })
                .await
                .map_err(|e| BootstrapRunError::Failed(format!("Extract task panicked: {e}")))?;

                match extract_res {
                    Ok(res) => {
                        for w in res.warnings {
                            emit_log(tx, format!("Extract warning ({}): {w}", pkg.name));
                        }
                    }
                    Err(e) if e.code() == "cancelled" => {
                        let _ = fs::remove_dir_all(&version_dir);
                        return Err(BootstrapRunError::Cancelled);
                    }
                    Err(e) => {
                        let _ = fs::remove_dir_all(&version_dir);
                        return Err(BootstrapRunError::Failed(format!(
                            "Failed to extract '{}': {e}",
                            pkg.name
                        )));
                    }
                }
            }

            // Write AppSettings.xml
            fs::write(version_dir.join("AppSettings.xml"), APP_SETTINGS_XML).map_err(|e| {
                BootstrapRunError::Failed(format!("Failed to write AppSettings.xml: {e}"))
            })?;

            // Update distribution state & clear ForceReinstall
            dist_state.version_guid = latest_guid.clone();
            dist_state.package_hashes.clear();
            let mut total_kb: i64 = 0;
            for pkg in &manifest_packages {
                dist_state
                    .package_hashes
                    .insert(pkg.name.clone(), pkg.signature.clone());
                total_kb += (pkg.size.max(0) + pkg.packed_size.max(0)) / 1024;
            }
            dist_state.size = total_kb;
            dist_state
                .save(&state_path)
                .map_err(BootstrapRunError::Failed)?;

            let (mut app_state, _) = AppState::load(&cfg.paths.state_file);
            if app_state.force_reinstall {
                app_state.force_reinstall = false;
                let _ = app_state.save(&cfg.paths.state_file);
            }

            cleanup_unused_versions_and_downloads(&cfg.paths, tx);
        }
    }

    if cancel.is_cancelled() {
        return Err(BootstrapRunError::Cancelled);
    }

    let version_dir = cfg.paths.versions.join(&latest_guid);
    let exe_path = version_dir.join(cfg.target.exe_name());
    if !exe_path.is_file() {
        return Err(BootstrapRunError::Failed(format!(
            "Expected executable was not found after install: {}",
            exe_path.display()
        )));
    }

    // 4. Apply Modifications & FastFlags
    emit_stage(
        tx,
        BootstrapPhase::ApplyingMods,
        format!("Applying modifications & FastFlags for {product}..."),
        true,
    );
    notify();

    prepare_custom_font_families(&cfg.paths, &version_dir, tx);

    let sync_req = SyncModsRequest {
        modifications_dir: cfg.paths.modifications.to_string_lossy().into_owned(),
        version_dir: version_dir.to_string_lossy().into_owned(),
        use_fastflag_manager: cfg.use_fastflag_manager,
        is_player_mode: cfg.target == LaunchTarget::Player,
        previous_mod_manifest: dist_state.mod_manifest.clone(),
        package_directory_map: pkg_dir_map.clone(),
    };

    let sync_res = tokio::task::spawn_blocking({
        let cancel_c = cancel.clone();
        move || sync_mods(&sync_req, Some(&cancel_c))
    })
    .await
    .map_err(|e| BootstrapRunError::Failed(format!("Mod sync task panicked: {e}")))?
    .map_err(|e| BootstrapRunError::Failed(format!("Mod sync failed: {e}")))?;

    for line in sync_res.logs {
        emit_log(tx, line);
    }

    if sync_res.cancelled || cancel.is_cancelled() {
        return Err(BootstrapRunError::Cancelled);
    }

    // Restore any original package files whose mods were removed
    if !sync_res.packages_to_restore.is_empty() {
        if let Some(ref base_url) = mirror_base {
            for (pkg_name, files) in &sync_res.packages_to_restore {
                if cancel.is_cancelled() {
                    return Err(BootstrapRunError::Cancelled);
                }
                if let Some(pkg) = manifest_packages.iter().find(|p| &p.name == pkg_name) {
                    let dl_path = cfg.paths.downloads.join(&pkg.signature);
                    let dl_req = DownloadRequest {
                        url: format!("{base_url}/{latest_guid}-{}", pkg.name),
                        download_path: dl_path.to_string_lossy().into_owned(),
                        roblox_cache_path: None,
                        expected_md5: pkg.signature.clone(),
                        packed_size: pkg.packed_size.max(0) as u64,
                        max_retries: 3,
                        http_fallback: true,
                    };
                    if download_package(&client, &dl_req, Some(cancel), None::<fn(i64, u64)>)
                        .await
                        .is_ok()
                    {
                        if let Some(sub_dir) = pkg_dir_map.get(&pkg.name) {
                            let dest = join_relative_subpath(&version_dir, sub_dir);
                            let ex_req = ExtractRequest {
                                zip_path: dl_path.to_string_lossy().into_owned(),
                                dest_dir: dest.to_string_lossy().into_owned(),
                                files: Some(files.clone()),
                                ignore_ttf_errors: true,
                            };
                            let _ = extract_package(&ex_req, Some(cancel));
                        }
                    }
                }
            }
        }
    }

    dist_state.mod_manifest = sync_res.mod_manifest;
    let _ = dist_state.save(&state_path);

    // 5. Launch Roblox executable
    emit_stage(
        tx,
        BootstrapPhase::Launching,
        format!("Starting {product}..."),
        true,
    );
    notify();

    let mut launched = false;
    let mut spawned_child = None;
    if cfg.spawn_process {
        let mut cmd = Command::new(&exe_path);
        cmd.current_dir(&version_dir);
        if !cfg.launch_args.is_empty() {
            cmd.args(&cfg.launch_args);
        }
        let child = cmd.spawn().map_err(|e| {
            BootstrapRunError::Failed(format!("Failed to launch {}: {e}", exe_path.display()))
        })?;
        spawned_child = Some(Arc::new(std::sync::Mutex::new(Some(child))));
        launched = true;
        emit_log(tx, format!("Spawned {}", exe_path.display()));
    }

    Ok((latest_guid, exe_path, launched, skipped_upgrade, spawned_child))
}

fn prepare_custom_font_families(paths: &AppPaths, version_dir: &Path, tx: &Sender<BootstrapEvent>) {
    let custom_font = paths.custom_font_file();
    let mod_families = paths
        .modifications
        .join("content")
        .join("fonts")
        .join("families");

    if !custom_font.is_file() {
        if mod_families.is_dir() {
            let _ = fs::remove_dir_all(&mod_families);
        }
        return;
    }

    let version_families = version_dir.join("content").join("fonts").join("families");
    if !version_families.is_dir() {
        return;
    }
    if fs::create_dir_all(&mod_families).is_err() {
        return;
    }

    let Ok(entries) = fs::read_dir(&version_families) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let target = mod_families.join(name);
        if target.exists() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut json) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let mut changed = false;
        if let Some(faces) = json.get_mut("faces").and_then(Value::as_array_mut) {
            for face in faces {
                if let Some(obj) = face.as_object_mut() {
                    let asset_key = if obj.contains_key("assetId") {
                        "assetId"
                    } else {
                        "AssetId"
                    };
                    if obj.get(asset_key).and_then(Value::as_str)
                        != Some("rbxasset://fonts/CustomFont.ttf")
                    {
                        obj.insert(
                            asset_key.to_string(),
                            Value::String("rbxasset://fonts/CustomFont.ttf".to_string()),
                        );
                        changed = true;
                    }
                }
            }
        }
        if changed {
            if let Ok(out) = serde_json::to_string_pretty(&json) {
                let _ = fs::write(&target, out);
            }
        }
    }

    emit_log(tx, "Prepared custom font family manifests.");
}

fn cleanup_unused_versions_and_downloads(paths: &AppPaths, tx: &Sender<BootstrapEvent>) {
    let (player_state, _) = DistributionState::load(&paths.player_state_file());
    let (studio_state, _) = DistributionState::load(&paths.studio_state_file());

    let mut active_guids = HashSet::new();
    if !player_state.version_guid.is_empty() {
        active_guids.insert(player_state.version_guid.clone());
    }
    if !studio_state.version_guid.is_empty() {
        active_guids.insert(studio_state.version_guid.clone());
    }

    if let Ok(entries) = fs::read_dir(&paths.versions) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !active_guids.contains(name) && fs::remove_dir_all(&p).is_ok() {
                emit_log(tx, format!("Cleaned old version folder: {name}"));
            }
        }
    }

    let mut active_hashes: HashSet<String> = HashSet::new();
    active_hashes.extend(player_state.package_hashes.values().cloned());
    active_hashes.extend(studio_state.package_hashes.values().cloned());

    if let Ok(entries) = fs::read_dir(&paths.downloads) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !active_hashes.contains(name) {
                let _ = fs::remove_file(&p);
            }
        }
    }
}
