use crate::error::UpdaterError;

pub fn parse_version(raw: &str) -> Result<[u64; 4], UpdaterError> {
    let mut trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(UpdaterError::InvalidVersion(raw.to_string()));
    }

    if let Some(rest) = trimmed.strip_prefix('v').or_else(|| trimmed.strip_prefix('V')) {
        trimmed = rest;
    }

    if let Some((before_plus, _)) = trimmed.split_once('+') {
        trimmed = before_plus;
    }

    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() < 2 || parts.len() > 4 {
        return Err(UpdaterError::InvalidVersion(raw.to_string()));
    }

    let mut parsed = [0u64; 4];
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(UpdaterError::InvalidVersion(raw.to_string()));
        }
        parsed[idx] = part
            .parse::<u64>()
            .map_err(|_| UpdaterError::InvalidVersion(raw.to_string()))?;
    }

    Ok(parsed)
}

/// Compares two version strings and returns `-1` if `v1 < v2`, `0` if equal, or `1` if `v1 > v2`.
pub fn compare_versions(v1: &str, v2: &str) -> Result<i32, UpdaterError> {
    let a = parse_version(v1)?;
    let b = parse_version(v2)?;

    Ok(match a.cmp(&b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    })
}
