pub mod checksum;
pub mod download;
pub mod error;
pub mod github;
pub mod version;

pub use checksum::{parse_expected_sha256, sha256_bytes, sha256_file};
pub use download::{download_update, DownloadUpdateRequest, DownloadUpdateResult};
pub use error::UpdaterError;
pub use github::{
    check_for_update, select_checksum_asset, select_release_asset, CheckUpdateRequest,
    CheckUpdateResult, ReleaseAsset, ReleaseInfo,
};
pub use version::{compare_versions, parse_version};
