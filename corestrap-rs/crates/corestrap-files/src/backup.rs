use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use corestrap_downloader::{create_zip, extract_package, CreateZipRequest, ExtractRequest, ZipEntrySpec};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::error::FilesError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupConfigRequest {
    pub output_zip_path: String,
    #[serde(default)]
    pub settings_path: Option<String>,
    #[serde(default)]
    pub fastflags_path: Option<String>,
    #[serde(default)]
    pub fastflag_profiles_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupConfigResult {
    pub files_written: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InspectBackupResult {
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreConfigRequest {
    pub zip_path: String,
    pub temp_dir: String,
    pub settings_path: String,
    pub fastflags_path: String,
    pub fastflag_profiles_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreConfigResult {
    pub files_restored: usize,
}

pub fn backup_config(req: &BackupConfigRequest) -> Result<BackupConfigResult, FilesError> {
    let mut entries = Vec::new();

    if let Some(settings) = req.settings_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if Path::new(settings).is_file() {
            entries.push(ZipEntrySpec {
                source_path: settings.to_string(),
                entry_name: "Config/Settings.json".to_string(),
            });
        }
    }

    if let Some(fastflags) = req.fastflags_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if Path::new(fastflags).is_file() {
            entries.push(ZipEntrySpec {
                source_path: fastflags.to_string(),
                entry_name: "Config/ClientAppSettings.json".to_string(),
            });
        }
    }

    if let Some(profiles_dir) = req
        .fastflag_profiles_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Ok(read_dir) = fs::read_dir(profiles_dir) {
            let mut profile_paths: Vec<PathBuf> = read_dir
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("json"))
                            .unwrap_or(false)
                })
                .collect();
            profile_paths.sort();

            for path in profile_paths {
                if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                    entries.push(ZipEntrySpec {
                        source_path: path.to_string_lossy().into_owned(),
                        entry_name: format!("FastFlagProfiles/{file_name}"),
                    });
                }
            }
        }
    }

    let res = create_zip(&CreateZipRequest {
        output_path: req.output_zip_path.clone(),
        entries,
        skip_unreadable: false,
    })
    .map_err(|e| FilesError::Downloader(e.to_string()))?;

    Ok(BackupConfigResult {
        files_written: res.files_written,
    })
}

pub fn inspect_backup(zip_path: &Path) -> Result<InspectBackupResult, FilesError> {
    let file = File::open(zip_path).map_err(|e| FilesError::InvalidArchive(e.to_string()))?;
    let mut archive = ZipArchive::new(file).map_err(|e| FilesError::InvalidArchive(e.to_string()))?;
    let mut files = Vec::new();

    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| FilesError::InvalidArchive(e.to_string()))?;
        let normalized = entry.name().replace('\\', "/");
        let normalized = normalized.trim_start_matches('/');
        if normalized.is_empty() || normalized.ends_with('/') || normalized.contains("..") {
            continue;
        }

        if normalized.eq_ignore_ascii_case("Config/Settings.json")
            || normalized.eq_ignore_ascii_case("Config/ClientAppSettings.json")
        {
            files.push(normalized.to_string());
        } else if normalized.len() > "FastFlagProfiles/".len()
            && normalized[.."FastFlagProfiles/".len()].eq_ignore_ascii_case("FastFlagProfiles/")
            && normalized.to_ascii_lowercase().ends_with(".json")
        {
            let rel = &normalized["FastFlagProfiles/".len()..];
            if !rel.is_empty() && !rel.contains('/') {
                files.push(normalized.to_string());
            }
        }
    }

    Ok(InspectBackupResult { files })
}

pub fn restore_backup(req: &RestoreConfigRequest) -> Result<RestoreConfigResult, FilesError> {
    let zip_path = Path::new(&req.zip_path);
    let inspected = inspect_backup(zip_path)?;
    if inspected.files.is_empty() {
        return Err(FilesError::InvalidBackup(
            "The selected ZIP file does not contain a valid Rustrap configuration backup."
                .to_string(),
        ));
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let extract_dir = Path::new(&req.temp_dir).join(format!("RestoreBackup-{nonce}"));

    let result = (|| -> Result<RestoreConfigResult, FilesError> {
        extract_package(
            &ExtractRequest {
                zip_path: req.zip_path.clone(),
                dest_dir: extract_dir.to_string_lossy().into_owned(),
                files: Some(inspected.files.clone()),
                ignore_ttf_errors: false,
            },
            None,
        )
        .map_err(|e| FilesError::Downloader(e.to_string()))?;

        let mut validated: Vec<(PathBuf, PathBuf)> = Vec::new();
        for rel in &inspected.files {
            let mut extracted_path = extract_dir.clone();
            for part in rel.split('/') {
                extracted_path.push(part);
            }
            if !extracted_path.is_file() {
                continue;
            }

            let content = fs::read_to_string(&extracted_path)?;
            serde_json::from_str::<serde_json::Value>(&content)
                .map_err(|e| FilesError::InvalidJson(format!("{rel}: {e}")))?;

            if rel.eq_ignore_ascii_case("Config/Settings.json") {
                validated.push((extracted_path, PathBuf::from(&req.settings_path)));
            } else if rel.eq_ignore_ascii_case("Config/ClientAppSettings.json") {
                validated.push((extracted_path, PathBuf::from(&req.fastflags_path)));
            } else if let Some(file_name) = Path::new(rel).file_name() {
                validated.push((
                    extracted_path,
                    Path::new(&req.fastflag_profiles_dir).join(file_name),
                ));
            }
        }

        let mut restored = 0usize;
        for (src, dst) in validated {
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&src, &dst)?;
            restored += 1;
        }

        Ok(RestoreConfigResult {
            files_restored: restored,
        })
    })();

    let _ = fs::remove_dir_all(&extract_dir);
    result
}
