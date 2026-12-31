use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::error::RobloxApiError;
use crate::http::{
    deserialize_null_default, deserialize_null_vec, get_json, resolve_timeout, resolve_user_agent,
    trim_base_url,
};
use crate::thumbnails::{RawThumbnailResponse, ThumbnailInfo};

pub const DEFAULT_GAMES_BASE_URL: &str = "https://games.roblox.com";
pub const DEFAULT_USERS_BASE_URL: &str = "https://users.roblox.com";
pub const DEFAULT_THUMBNAILS_BASE_URL: &str = "https://thumbnails.roblox.com";
const DEFAULT_ICON_SIZE: &str = "128x128";
const DEFAULT_AVATAR_SIZE: &str = "180x180";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniverseDetailsRequest {
    pub universe_ids: Vec<i64>,
    #[serde(default)]
    pub games_base_url: Option<String>,
    #[serde(default)]
    pub thumbnails_base_url: Option<String>,
    #[serde(default)]
    pub icon_size: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GameCreatorInfo {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub creator_type: String,
    pub is_rnv_account: bool,
    pub has_verified_badge: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameDetailInfo {
    pub id: i64,
    pub root_place_id: i64,
    pub name: String,
    pub description: String,
    pub source_name: String,
    pub source_description: String,
    pub creator: GameCreatorInfo,
    pub price: Option<i64>,
    pub allowed_gear_genres: Vec<String>,
    pub allowed_gear_categories: Vec<String>,
    pub is_genre_enforced: bool,
    pub copying_allowed: bool,
    pub playing: i64,
    pub visits: i64,
    pub max_players: i32,
    pub created: String,
    pub updated: String,
    pub studio_access_to_apis_allowed: bool,
    pub create_vip_servers_allowed: bool,
    pub universe_avatar_type: String,
    pub genre: String,
    pub is_all_genre: bool,
    pub is_favorited_by_user: bool,
    pub favorited_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniverseDetailEntry {
    pub data: GameDetailInfo,
    pub thumbnail: ThumbnailInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDetailsRequest {
    pub user_id: i64,
    #[serde(default)]
    pub users_base_url: Option<String>,
    #[serde(default)]
    pub thumbnails_base_url: Option<String>,
    #[serde(default)]
    pub avatar_size: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub description: String,
    pub created: String,
    pub is_banned: bool,
    pub external_app_display_name: String,
    pub has_verified_badge: bool,
    pub id: i64,
    pub name: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDetailResult {
    pub data: UserInfo,
    pub thumbnail: ThumbnailInfo,
}

#[derive(Debug, Deserialize)]
struct ApiArrayResponse<T> {
    #[serde(
        default = "Vec::new",
        deserialize_with = "deserialize_null_vec",
        bound(deserialize = "T: Deserialize<'de>")
    )]
    data: Vec<T>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGameCreator {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(rename = "type", default, deserialize_with = "deserialize_null_default")]
    creator_type: String,
    #[serde(
        rename = "isRNVAccount",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    is_rnv_account: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    has_verified_badge: bool,
}

impl RawGameCreator {
    fn into_info(self) -> GameCreatorInfo {
        GameCreatorInfo {
            id: self.id,
            name: self.name,
            creator_type: self.creator_type,
            is_rnv_account: self.is_rnv_account,
            has_verified_badge: self.has_verified_badge,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGameDetail {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    root_place_id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    description: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    source_name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    source_description: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    creator: RawGameCreator,
    #[serde(default)]
    price: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    allowed_gear_genres: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    allowed_gear_categories: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    is_genre_enforced: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    copying_allowed: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    playing: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    visits: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    max_players: i32,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    created: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    updated: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    studio_access_to_apis_allowed: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    create_vip_servers_allowed: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    universe_avatar_type: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    genre: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    is_all_genre: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    is_favorited_by_user: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    favorited_count: i64,
}

impl RawGameDetail {
    fn into_info(self) -> GameDetailInfo {
        GameDetailInfo {
            id: self.id,
            root_place_id: self.root_place_id,
            name: self.name,
            description: self.description,
            source_name: self.source_name,
            source_description: self.source_description,
            creator: self.creator.into_info(),
            price: self.price,
            allowed_gear_genres: self.allowed_gear_genres,
            allowed_gear_categories: self.allowed_gear_categories,
            is_genre_enforced: self.is_genre_enforced,
            copying_allowed: self.copying_allowed,
            playing: self.playing,
            visits: self.visits,
            max_players: self.max_players,
            created: self.created,
            updated: self.updated,
            studio_access_to_apis_allowed: self.studio_access_to_apis_allowed,
            create_vip_servers_allowed: self.create_vip_servers_allowed,
            universe_avatar_type: self.universe_avatar_type,
            genre: self.genre,
            is_all_genre: self.is_all_genre,
            is_favorited_by_user: self.is_favorited_by_user,
            favorited_count: self.favorited_count,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawUserResponse {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    description: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    created: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    is_banned: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    external_app_display_name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    has_verified_badge: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    display_name: String,
}

impl RawUserResponse {
    fn into_info(self) -> UserInfo {
        UserInfo {
            description: self.description,
            created: self.created,
            is_banned: self.is_banned,
            external_app_display_name: self.external_app_display_name,
            has_verified_badge: self.has_verified_badge,
            id: self.id,
            name: self.name,
            display_name: self.display_name,
        }
    }
}

pub async fn fetch_universe_details(
    client: &reqwest::Client,
    req: &UniverseDetailsRequest,
) -> Result<Vec<UniverseDetailEntry>, RobloxApiError> {
    let mut seen = HashSet::new();
    let mut unique_ids = Vec::new();
    for &id in &req.universe_ids {
        if seen.insert(id) {
            unique_ids.push(id);
        }
    }

    if unique_ids.is_empty() {
        return Ok(Vec::new());
    }

    let games_base = trim_base_url(req.games_base_url.as_deref(), DEFAULT_GAMES_BASE_URL);
    let thumbs_base = trim_base_url(
        req.thumbnails_base_url.as_deref(),
        DEFAULT_THUMBNAILS_BASE_URL,
    );
    let icon_size = match req.icon_size.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => value,
        _ => DEFAULT_ICON_SIZE,
    };
    let user_agent = resolve_user_agent(req.user_agent.as_deref());
    let timeout = resolve_timeout(req.timeout_secs);

    let ids_csv = unique_ids
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");

    let games_url = format!("{games_base}/v1/games?universeIds={ids_csv}");
    let games_resp: ApiArrayResponse<RawGameDetail> =
        get_json(client, &games_url, user_agent, timeout).await?;

    if games_resp.data.is_empty() {
        return Ok(Vec::new());
    }

    let thumbs_url = format!(
        "{thumbs_base}/v1/games/icons?universeIds={ids_csv}&returnPolicy=PlaceHolder&size={icon_size}&format=Png&isCircular=false"
    );
    let thumbs_resp: ApiArrayResponse<RawThumbnailResponse> =
        get_json(client, &thumbs_url, user_agent, timeout).await?;

    if thumbs_resp.data.is_empty() {
        return Err(RobloxApiError::InvalidHttpResponse(
            "Roblox API for Game Thumbnails returned invalid data".to_string(),
        ));
    }

    let mut games_by_id: HashMap<i64, GameDetailInfo> = games_resp
        .data
        .into_iter()
        .map(|g| {
            let info = g.into_info();
            (info.id, info)
        })
        .collect();

    let mut thumbs_by_id: HashMap<i64, ThumbnailInfo> = thumbs_resp
        .data
        .into_iter()
        .map(|t| {
            let info = t.into_info();
            (info.target_id, info)
        })
        .collect();

    let mut entries = Vec::with_capacity(unique_ids.len());
    for id in unique_ids {
        if let Some(data) = games_by_id.remove(&id) {
            let thumbnail = thumbs_by_id.remove(&id).unwrap_or_else(|| ThumbnailInfo {
                request_id: None,
                error_code: 0,
                error_message: None,
                target_id: id,
                state: "Error".to_string(),
                image_url: None,
            });
            entries.push(UniverseDetailEntry { data, thumbnail });
        }
    }

    Ok(entries)
}

pub async fn fetch_user_details(
    client: &reqwest::Client,
    req: &UserDetailsRequest,
) -> Result<UserDetailResult, RobloxApiError> {
    let users_base = trim_base_url(req.users_base_url.as_deref(), DEFAULT_USERS_BASE_URL);
    let thumbs_base = trim_base_url(
        req.thumbnails_base_url.as_deref(),
        DEFAULT_THUMBNAILS_BASE_URL,
    );
    let avatar_size = match req.avatar_size.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => value,
        _ => DEFAULT_AVATAR_SIZE,
    };
    let user_agent = resolve_user_agent(req.user_agent.as_deref());
    let timeout = resolve_timeout(req.timeout_secs);

    let user_url = format!("{users_base}/v1/users/{}", req.user_id);
    let thumb_url = format!(
        "{thumbs_base}/v1/users/avatar-headshot?userIds={}&size={avatar_size}&format=Png&isCircular=false",
        req.user_id
    );

    let (user_res, thumb_res) = tokio::join!(
        get_json::<RawUserResponse>(client, &user_url, user_agent, timeout),
        get_json::<ApiArrayResponse<RawThumbnailResponse>>(client, &thumb_url, user_agent, timeout),
    );

    let user = user_res?;
    let thumbs = thumb_res?;
    let first_thumb = thumbs.data.into_iter().next().ok_or_else(|| {
        RobloxApiError::InvalidHttpResponse(
            "Roblox API for Thumbnails returned invalid data".to_string(),
        )
    })?;

    Ok(UserDetailResult {
        data: user.into_info(),
        thumbnail: first_thumb.into_info(),
    })
}
