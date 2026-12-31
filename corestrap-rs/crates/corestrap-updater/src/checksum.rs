use std::path::Path;

use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use crate::error::UpdaterError;

pub fn bytes_to_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn sha256_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    bytes_to_hex_lower(&digest)
}

pub async fn sha256_file(path: &Path) -> Result<String, UpdaterError> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];

    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    let digest = hasher.finalize();
    Ok(bytes_to_hex_lower(&digest))
}

pub fn parse_expected_sha256(checksums_content: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim();
    if checksums_content.trim().is_empty() || target.is_empty() {
        return None;
    }

    for raw_line in checksums_content.split(|c| c == '\r' || c == '\n') {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some(sep_idx) = line.find(|c: char| c == ' ' || c == '\t') else {
            continue;
        };

        let hash = line[..sep_idx].trim();
        let mut raw_filename = line[sep_idx + 1..].trim();
        if let Some(stripped) = raw_filename.strip_prefix('*') {
            raw_filename = stripped.trim();
        }

        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }

        let normalized_path = raw_filename.replace('\\', "/");
        let basename = normalized_path
            .rsplit('/')
            .next()
            .unwrap_or(raw_filename);

        if raw_filename.eq_ignore_ascii_case(target) || basename.eq_ignore_ascii_case(target) {
            return Some(hash.to_ascii_lowercase());
        }
    }

    None
}
