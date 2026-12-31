use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanCacheRequest {
    #[serde(default)]
    pub logs_dir: String,
    #[serde(default)]
    pub temp_logs_dir: String,
    #[serde(default)]
    pub temp_updates_dir: String,
    #[serde(default)]
    pub downloads_dir: String,
    #[serde(default)]
    pub active_log_path: Option<String>,
    #[serde(default)]
    pub current_process_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CacheStats {
    pub logs_and_temp_count: u64,
    pub logs_and_temp_bytes: u64,
    pub downloads_count: u64,
    pub downloads_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanCacheRequest {
    pub scan: ScanCacheRequest,
    pub clean_logs: bool,
    pub clean_downloads: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanCacheResult {
    pub deleted_count: u64,
    pub skipped_count: u64,
    pub freed_bytes: u64,
    pub stats: CacheStats,
    pub logs: Vec<String>,
}

fn normalize_path_key(path: &Path) -> String {
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy();
    if cfg!(windows) {
        s.to_ascii_lowercase()
    } else {
        s.into_owned()
    }
}

fn collect_files_recursive(
    dir: &Path,
    recursive: bool,
    exclude_key: Option<&str>,
    seen_keys: &mut HashSet<String>,
    out_files: &mut Vec<PathBuf>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };

        if file_type.is_dir() {
            if recursive {
                collect_files_recursive(&path, true, exclude_key, seen_keys, out_files);
            }
        } else if file_type.is_file() {
            let key = normalize_path_key(&path);
            if let Some(excl) = exclude_key {
                if key == excl {
                    continue;
                }
            }
            if seen_keys.insert(key) {
                out_files.push(path);
            }
        }
    }
}

fn collect_logs_and_temp(req: &ScanCacheRequest) -> Vec<PathBuf> {
    let active_log_key = req
        .active_log_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| normalize_path_key(Path::new(s)));

    let process_key = req
        .current_process_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| normalize_path_key(Path::new(s)));

    let mut seen = HashSet::new();
    let mut files = Vec::new();

    if !req.logs_dir.trim().is_empty() {
        collect_files_recursive(
            Path::new(req.logs_dir.trim()),
            false,
            active_log_key.as_deref(),
            &mut seen,
            &mut files,
        );
    }
    if !req.temp_logs_dir.trim().is_empty() {
        collect_files_recursive(
            Path::new(req.temp_logs_dir.trim()),
            false,
            active_log_key.as_deref(),
            &mut seen,
            &mut files,
        );
    }
    if !req.temp_updates_dir.trim().is_empty() {
        collect_files_recursive(
            Path::new(req.temp_updates_dir.trim()),
            true,
            process_key.as_deref(),
            &mut seen,
            &mut files,
        );
    }

    files
}

fn collect_downloads(req: &ScanCacheRequest) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    if !req.downloads_dir.trim().is_empty() {
        collect_files_recursive(
            Path::new(req.downloads_dir.trim()),
            false,
            None,
            &mut seen,
            &mut files,
        );
    }
    files
}

fn compute_stats(files: &[PathBuf]) -> (u64, u64) {
    let mut count = 0u64;
    let mut bytes = 0u64;
    for file in files {
        if let Ok(meta) = fs::metadata(file) {
            bytes += meta.len();
            count += 1;
        }
    }
    (count, bytes)
}

pub fn scan_cache(req: &ScanCacheRequest) -> CacheStats {
    let logs_files = collect_logs_and_temp(req);
    let dl_files = collect_downloads(req);
    let (logs_and_temp_count, logs_and_temp_bytes) = compute_stats(&logs_files);
    let (downloads_count, downloads_bytes) = compute_stats(&dl_files);

    CacheStats {
        logs_and_temp_count,
        logs_and_temp_bytes,
        downloads_count,
        downloads_bytes,
    }
}

fn remove_empty_subdirs(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            remove_empty_subdirs(&path);
            let is_empty = fs::read_dir(&path)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false);
            if is_empty {
                let _ = fs::remove_dir(&path);
            }
        }
    }
}

pub fn clean_cache(req: &CleanCacheRequest) -> CleanCacheResult {
    let mut seen = HashSet::new();
    let mut targets = Vec::new();

    if req.clean_logs {
        for f in collect_logs_and_temp(&req.scan) {
            let key = normalize_path_key(&f);
            if seen.insert(key) {
                targets.push(f);
            }
        }
    }
    if req.clean_downloads {
        for f in collect_downloads(&req.scan) {
            let key = normalize_path_key(&f);
            if seen.insert(key) {
                targets.push(f);
            }
        }
    }

    let mut deleted_count = 0u64;
    let mut skipped_count = 0u64;
    let mut freed_bytes = 0u64;
    let mut logs = Vec::new();

    for path in targets {
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        match fs::remove_file(&path) {
            Ok(()) => {
                deleted_count += 1;
                freed_bytes += size;
            }
            Err(err) => {
                skipped_count += 1;
                logs.push(format!("Could not delete '{}': {}", path.display(), err));
            }
        }
    }

    if req.clean_logs && !req.scan.temp_updates_dir.trim().is_empty() {
        remove_empty_subdirs(Path::new(req.scan.temp_updates_dir.trim()));
    }

    let stats = scan_cache(&req.scan);

    CleanCacheResult {
        deleted_count,
        skipped_count,
        freed_bytes,
        stats,
        logs,
    }
}
