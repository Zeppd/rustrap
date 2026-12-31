use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::cancel::CancelToken;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ExtractRequest {
    pub zip_path: String,
    pub dest_dir: String,
    #[serde(default)]
    pub files: Option<Vec<String>>,
    #[serde(default = "default_true")]
    pub ignore_ttf_errors: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct ExtractResult {
    pub extracted_files: usize,
    pub all_succeeded: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Error)]
pub enum ExtractError {
    #[error("Extraction was cancelled")]
    Cancelled,
    #[error("Unsafe archive path rejected (Zip Slip): {0}")]
    ZipSlip(String),
    #[error("Invalid ZIP archive: {0}")]
    ZipError(String),
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
}

impl ExtractError {
    pub fn code(&self) -> &'static str {
        match self {
            ExtractError::Cancelled => "cancelled",
            ExtractError::ZipSlip(_) => "zip_slip",
            ExtractError::ZipError(_) => "zip_error",
            ExtractError::IoError(_) => "io_error",
            ExtractError::InvalidInput(_) => "invalid_input",
        }
    }
}

fn normalize_zip_rel_path(raw: &str) -> Result<(String, PathBuf), ExtractError> {
    let replaced = raw.replace('\\', "/");
    let trimmed = replaced.trim_start_matches('/');

    // Guard against Windows drive prefixes (e.g., C:/foo) even on non-Windows hosts
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' && trimmed.as_bytes()[0].is_ascii_alphabetic() {
        return Err(ExtractError::ZipSlip(raw.to_string()));
    }

    let mut clean_parts = Vec::new();
    let mut out_path = PathBuf::new();

    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                clean_parts.push(s.into_owned());
                out_path.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ExtractError::ZipSlip(raw.to_string()));
            }
        }
    }

    Ok((clean_parts.join("/"), out_path))
}

pub fn extract_package(
    req: &ExtractRequest,
    cancel: Option<&CancelToken>,
) -> Result<ExtractResult, ExtractError> {
    if req.zip_path.trim().is_empty() {
        return Err(ExtractError::InvalidInput("zip_path cannot be empty".into()));
    }
    if req.dest_dir.trim().is_empty() {
        return Err(ExtractError::InvalidInput("dest_dir cannot be empty".into()));
    }

    let is_cancelled = || cancel.map(|c| c.is_cancelled()).unwrap_or(false);
    if is_cancelled() {
        return Err(ExtractError::Cancelled);
    }

    let dest_dir = Path::new(&req.dest_dir);
    fs::create_dir_all(dest_dir).map_err(|e| ExtractError::IoError(e.to_string()))?;

    let filter_set: Option<HashSet<String>> = req.files.as_ref().map(|list| {
        list.iter()
            .map(|f| {
                f.replace('\\', "/")
                    .trim_start_matches('/')
                    .to_ascii_lowercase()
            })
            .collect()
    });

    let zip_file = File::open(&req.zip_path).map_err(|e| ExtractError::IoError(e.to_string()))?;
    let mut archive = ZipArchive::new(zip_file).map_err(|e| ExtractError::ZipError(e.to_string()))?;

    let mut extracted_files = 0usize;
    let mut all_succeeded = true;
    let mut warnings = Vec::new();
    let mut buf = [0u8; 64 * 1024];

    for i in 0..archive.len() {
        if is_cancelled() {
            return Err(ExtractError::Cancelled);
        }

        let mut entry = archive
            .by_index(i)
            .map_err(|e| ExtractError::ZipError(e.to_string()))?;

        let raw_name = entry.name().to_string();
        let is_dir = entry.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\');

        let (norm_key, rel_path) = normalize_zip_rel_path(&raw_name)?;
        if rel_path.as_os_str().is_empty() {
            continue;
        }

        if let Some(ref allowed) = filter_set {
            if is_dir || !allowed.contains(&norm_key.to_ascii_lowercase()) {
                continue;
            }
        }

        let target_path = dest_dir.join(&rel_path);

        if is_dir {
            fs::create_dir_all(&target_path).map_err(|e| ExtractError::IoError(e.to_string()))?;
            continue;
        }

        if let Some(parent) = target_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| ExtractError::IoError(e.to_string()))?;
            }
        }

        let extract_res: io::Result<()> = (|| {
            let mut out = File::create(&target_path)?;
            loop {
                if is_cancelled() {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
            }
            out.flush()?;
            Ok(())
        })();

        match extract_res {
            Ok(()) => {
                extracted_files += 1;
            }
            Err(e) => {
                if is_cancelled() || e.kind() == io::ErrorKind::Interrupted {
                    let _ = fs::remove_file(&target_path);
                    return Err(ExtractError::Cancelled);
                }

                if req.ignore_ttf_errors && norm_key.to_ascii_lowercase().ends_with(".ttf") {
                    all_succeeded = false;
                    warnings.push(format!("Failed to extract {}: {}", norm_key, e));
                    continue;
                }

                return Err(ExtractError::IoError(format!(
                    "Failed to extract {}: {}",
                    norm_key, e
                )));
            }
        }
    }

    Ok(ExtractResult {
        extracted_files,
        all_succeeded,
        warnings,
    })
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ZipEntrySpec {
    pub source_path: String,
    pub entry_name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CreateZipRequest {
    pub output_path: String,
    pub entries: Vec<ZipEntrySpec>,
    #[serde(default)]
    pub skip_unreadable: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreateZipResult {
    pub files_written: usize,
    pub warnings: Vec<String>,
}

pub fn create_zip(req: &CreateZipRequest) -> Result<CreateZipResult, ExtractError> {
    if req.output_path.trim().is_empty() {
        return Err(ExtractError::InvalidInput("output_path cannot be empty".into()));
    }

    let output_path = Path::new(&req.output_path);
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| ExtractError::IoError(e.to_string()))?;
        }
    }

    let tmp_path = PathBuf::from(format!("{}.tmp", req.output_path));
    let mut files_written = 0usize;
    let mut warnings = Vec::new();

    let build_res = (|| -> Result<(), ExtractError> {
        let tmp_file =
            File::create(&tmp_path).map_err(|e| ExtractError::IoError(e.to_string()))?;
        let mut writer = ZipWriter::new(tmp_file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut buf = [0u8; 64 * 1024];

        for spec in &req.entries {
            let (norm_name, rel_path) = normalize_zip_rel_path(&spec.entry_name)?;
            if rel_path.as_os_str().is_empty() || norm_name.is_empty() {
                return Err(ExtractError::InvalidInput(format!(
                    "entry_name cannot be empty: '{}'",
                    spec.entry_name
                )));
            }

            let mut src = match File::open(&spec.source_path) {
                Ok(f) => f,
                Err(e) => {
                    if req.skip_unreadable {
                        warnings.push(format!("Failed to open '{}': {}", spec.source_path, e));
                        continue;
                    }
                    return Err(ExtractError::IoError(format!(
                        "Failed to open '{}': {}",
                        spec.source_path, e
                    )));
                }
            };

            writer
                .start_file(&norm_name, opts)
                .map_err(|e| ExtractError::ZipError(e.to_string()))?;

            loop {
                let n = match src.read(&mut buf) {
                    Ok(n) => n,
                    Err(e) => {
                        return Err(ExtractError::IoError(format!(
                            "Failed to read '{}': {}",
                            spec.source_path, e
                        )));
                    }
                };
                if n == 0 {
                    break;
                }
                writer
                    .write_all(&buf[..n])
                    .map_err(|e| ExtractError::ZipError(e.to_string()))?;
            }

            files_written += 1;
        }

        let mut finished = writer
            .finish()
            .map_err(|e| ExtractError::ZipError(e.to_string()))?;
        finished
            .flush()
            .map_err(|e| ExtractError::IoError(e.to_string()))?;
        drop(finished);
        Ok(())
    })();

    if let Err(err) = build_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if fs::rename(&tmp_path, output_path).is_err() {
        let retry_res = (|| -> io::Result<()> {
            if output_path.exists() {
                let _ = fs::remove_file(output_path);
            }
            if fs::rename(&tmp_path, output_path).is_ok() {
                return Ok(());
            }
            fs::copy(&tmp_path, output_path)?;
            let _ = fs::remove_file(&tmp_path);
            Ok(())
        })();

        if let Err(e) = retry_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(ExtractError::IoError(e.to_string()));
        }
    }

    Ok(CreateZipResult {
        files_written,
        warnings,
    })
}
