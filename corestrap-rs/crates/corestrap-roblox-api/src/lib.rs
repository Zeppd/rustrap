pub mod error;
pub mod games;
mod http;
pub mod ipinfo;
pub mod thumbnails;

pub use error::RobloxApiError;
pub use games::{
    fetch_universe_details, fetch_user_details, GameCreatorInfo, GameDetailInfo,
    UniverseDetailEntry, UniverseDetailsRequest, UserDetailResult, UserDetailsRequest, UserInfo,
    DEFAULT_GAMES_BASE_URL, DEFAULT_THUMBNAILS_BASE_URL, DEFAULT_USERS_BASE_URL,
};
pub use ipinfo::{
    format_location, is_valid_machine_address, query_server_location, ServerLocationRequest,
    ServerLocationResult, DEFAULT_IPINFO_BASE_URL,
};
pub use thumbnails::{
    fetch_thumbnails_batch, ThumbnailBatchRequest, ThumbnailBatchResult, ThumbnailInfo,
    ThumbnailRequestItem, DEFAULT_THUMBNAIL_BATCH_URL,
};
