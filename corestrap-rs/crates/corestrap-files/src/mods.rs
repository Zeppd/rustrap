use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use corestrap_downloader::{md5_file, CancelToken};
use serde::{Deserialize, Serialize};

use crate::error::FilesError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncModsRequest {
    pub modifications_dir: String,
    pub version_dir: String,
    pub use_fastflag_manager: bool,
    pub is_player_mode: bool,
    #[serde(default)]
    pub previous_mod_manifest: Vec<String>,
    #[serde(default)]
    pub package_directory_map: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncModsResult {
    pub all_succeeded: bool,
    pub cancelled: bool,
    pub mod_manifest: Vec<String>,
    pub packages_to_restore: HashMap<String, Vec<String>>,
    pub logs: Vec<String>,
}

fn collect_all_files_sorted(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), FilesError> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .collect();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            collect_all_files_sorted(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn clear_readonly_if_exists(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

fn set_readonly_if_exists(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if !perms.readonly() {
            perms.set_readonly(true);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

pub fn sync_mods(
    req: &SyncModsRequest,
    cancel_token: Option<&CancelToken>,
) -> Result<SyncModsResult, FilesError> {
    let mods_root = Path::new(&req.modifications_dir);
    let version_root = Path::new(&req.version_dir);

    fs::create_dir_all(mods_root)?;

    let mut all_files = Vec::new();
    collect_all_files_sorted(mods_root, &mut all_files)?;

    let mut all_succeeded = true;
    let mut mod_manifest = Vec::new();
    let mut mod_manifest_lookup = HashSet::new();
    let mut logs = Vec::new();

    for file in all_files {
        if cancel_token.map(CancelToken::is_cancelled).unwrap_or(false) {
            return Ok(SyncModsResult {
                all_succeeded,
                cancelled: true,
                mod_manifest,
                packages_to_restore: HashMap::new(),
                logs,
            });
        }

        let Ok(rel_path) = file.strip_prefix(mods_root) else {
            continue;
        };
        let relative_file = rel_path.to_string_lossy().into_owned();
        let normalized_rel = relative_file.replace('\\', "/");

        if relative_file == "README.txt" {
            let _ = fs::remove_file(&file);
            continue;
        }

        if !req.use_fastflag_manager
            && normalized_rel.eq_ignore_ascii_case("ClientSettings/ClientAppSettings.json")
        {
            continue;
        }

        if normalized_rel.to_ascii_lowercase().ends_with(".lock") {
            continue;
        }

        if req.is_player_mode && normalized_rel.to_ascii_lowercase().ends_with(".mesh") {
            continue;
        }

        mod_manifest_lookup.insert(relative_file.clone());
        mod_manifest.push(relative_file.clone());

        let dst = version_root.join(rel_path);
        if dst.is_file() {
            if let (Ok(src_md5), Ok(dst_md5)) = (md5_file(&file), md5_file(&dst)) {
                if src_md5 == dst_md5 {
                    logs.push(format!(
                        "{relative_file} already exists in the version folder, and is a match"
                    ));
                    continue;
                }
            }
        }

        if let Some(parent) = dst.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                logs.push(format!(
                    "Failed to apply modification ({relative_file}): {err}"
                ));
                all_succeeded = false;
                continue;
            }
        }

        clear_readonly_if_exists(&dst);
        match fs::copy(&file, &dst) {
            Ok(_) => {
                set_readonly_if_exists(&dst);
                logs.push(format!(
                    "{relative_file} has been copied to the version folder"
                ));
            }
            Err(err) => {
                logs.push(format!(
                    "Failed to apply modification ({relative_file}): {err}"
                ));
                all_succeeded = false;
            }
        }
    }

    let mut packages_to_restore: HashMap<String, Vec<String>> = HashMap::new();

    for file_location in &req.previous_mod_manifest {
        if mod_manifest_lookup.contains(file_location) {
            continue;
        }

        let matched = req
            .package_directory_map
            .iter()
            .filter(|(_, prefix)| !prefix.is_empty() && file_location.starts_with(prefix.as_str()))
            .max_by_key(|(_, prefix)| prefix.len());

        match matched {
            None => {
                logs.push(format!(
                    "{file_location} was removed as a mod but does not belong to a package"
                ));
                let mut version_file = version_root.to_path_buf();
                for part in file_location.split(['\\', '/']).filter(|p| !p.is_empty()) {
                    version_file.push(part);
                }
                if version_file.is_file() {
                    clear_readonly_if_exists(&version_file);
                    let _ = fs::remove_file(&version_file);
                }
            }
            Some((package_name, prefix)) => {
                let inner_file = file_location[prefix.len()..].to_string();
                packages_to_restore
                    .entry(package_name.clone())
                    .or_default()
                    .push(inner_file);
                logs.push(format!(
                    "{file_location} was removed as a mod, restoring from {package_name}"
                ));
            }
        }
    }

    Ok(SyncModsResult {
        all_succeeded,
        cancelled: false,
        mod_manifest,
        packages_to_restore,
        logs,
    })
}
