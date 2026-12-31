use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::ipc::DiscordIpcClient;

const THUMBNAIL_CACHE_CAPACITY: usize = 20;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresenceTimestamps {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresenceAssets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresenceButton {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresenceActivity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamps: Option<PresenceTimestamps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<PresenceAssets>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub buttons: Vec<PresenceButton>,
}

impl PresenceActivity {
    pub fn to_discord_json(&self) -> Value {
        let mut map = Map::new();
        if let Some(ref d) = self.details {
            if !d.is_empty() {
                map.insert("details".into(), Value::String(d.clone()));
            }
        }
        if let Some(ref s) = self.state {
            if !s.is_empty() {
                map.insert("state".into(), Value::String(s.clone()));
            }
        }
        if let Some(ref ts) = self.timestamps {
            let mut ts_map = Map::new();
            if let Some(start) = ts.start {
                ts_map.insert("start".into(), json!(start));
            }
            if let Some(end) = ts.end {
                ts_map.insert("end".into(), json!(end));
            }
            if !ts_map.is_empty() {
                map.insert("timestamps".into(), Value::Object(ts_map));
            }
        }
        if let Some(ref a) = self.assets {
            let mut a_map = Map::new();
            if let Some(ref k) = a.large_image {
                if !k.is_empty() {
                    a_map.insert("large_image".into(), Value::String(k.clone()));
                }
            }
            if let Some(ref t) = a.large_text {
                if !t.is_empty() {
                    a_map.insert("large_text".into(), Value::String(t.clone()));
                }
            }
            if let Some(ref k) = a.small_image {
                if !k.is_empty() {
                    a_map.insert("small_image".into(), Value::String(k.clone()));
                }
            }
            if let Some(ref t) = a.small_text {
                if !t.is_empty() {
                    a_map.insert("small_text".into(), Value::String(t.clone()));
                }
            }
            if !a_map.is_empty() {
                map.insert("assets".into(), Value::Object(a_map));
            }
        }
        if !self.buttons.is_empty() {
            let btns: Vec<Value> = self
                .buttons
                .iter()
                .map(|b| json!({ "label": b.label, "url": b.url }))
                .collect();
            map.insert("buttons".into(), Value::Array(btns));
        }
        Value::Object(map)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GamePresenceInput {
    pub place_id: i64,
    pub universe_name: String,
    pub creator_name: String,
    #[serde(default)]
    pub creator_verified: bool,
    #[serde(default = "default_public")]
    pub server_type: String,
    pub time_started_unix: i64,
    #[serde(default)]
    pub large_image_url: String,
    #[serde(default = "default_roblox")]
    pub small_image_key: String,
    #[serde(default = "default_roblox_cap")]
    pub small_image_text: String,
    #[serde(default)]
    pub hide_rpc_buttons: bool,
    #[serde(default)]
    pub show_account_on_rpc: bool,
    #[serde(default)]
    pub rpc_launch_data: String,
    #[serde(default)]
    pub invite_deeplink: String,
}

fn default_public() -> String {
    "Public".into()
}
fn default_roblox() -> String {
    "roblox".into()
}
fn default_roblox_cap() -> String {
    "Roblox".into()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RpcMessageInput {
    pub command: String,
    #[serde(default)]
    pub data: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct RpcContextInput {
    #[serde(default)]
    pub show_account_on_rpc: bool,
    #[serde(default)]
    pub hide_rpc_buttons: bool,
    #[serde(default = "default_public")]
    pub server_type: String,
    #[serde(default)]
    pub place_id: i64,
    #[serde(default)]
    pub rpc_launch_data: String,
    #[serde(default)]
    pub invite_deeplink: String,
    #[serde(default = "default_true")]
    pub implicit_update: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
struct SetRichPresenceImage {
    #[serde(rename = "assetId")]
    asset_id: Option<u64>,
    #[serde(rename = "hoverText")]
    hover_text: Option<String>,
    #[serde(default)]
    clear: bool,
    #[serde(default)]
    reset: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
struct SetRichPresencePayload {
    details: Option<String>,
    state: Option<String>,
    #[serde(rename = "timeStart")]
    time_start: Option<u64>,
    #[serde(rename = "timeEnd")]
    time_end: Option<u64>,
    #[serde(rename = "smallImage")]
    small_image: Option<SetRichPresenceImage>,
    #[serde(rename = "largeImage")]
    large_image: Option<SetRichPresenceImage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProcessRpcResult {
    pub fetch_small_asset_id: Option<u64>,
    pub fetch_large_asset_id: Option<u64>,
    pub updated: bool,
    pub queued: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ApplyThumbnailsInput {
    pub small_id: Option<u64>,
    pub small_url: Option<String>,
    pub large_id: Option<u64>,
    pub large_url: Option<String>,
    #[serde(default = "default_true")]
    pub implicit_update: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcStateSnapshot {
    pub connected: bool,
    pub visible: bool,
    pub queued_messages: usize,
    pub thumbnail_cache_len: usize,
    pub current_presence: Option<PresenceActivity>,
}

pub struct PresenceManager {
    ipc: DiscordIpcClient,
    current_presence: Option<PresenceActivity>,
    original_presence: Option<PresenceActivity>,
    message_queue: VecDeque<(RpcMessageInput, RpcContextInput)>,
    thumbnail_cache: VecDeque<(u64, String)>,
    visible: bool,
}

impl PresenceManager {
    pub fn new(client_id: impl Into<String>, custom_endpoint: Option<String>) -> Self {
        Self {
            ipc: DiscordIpcClient::new(client_id, custom_endpoint),
            current_presence: None,
            original_presence: None,
            message_queue: VecDeque::new(),
            thumbnail_cache: VecDeque::new(),
            visible: true,
        }
    }

    pub fn connect(&mut self) -> Result<(), String> {
        self.ipc.connect().map_err(|e| e.to_string())
    }

    pub fn get_state(&self) -> RpcStateSnapshot {
        RpcStateSnapshot {
            connected: self.ipc.is_connected(),
            visible: self.visible,
            queued_messages: self.message_queue.len(),
            thumbnail_cache_len: self.thumbnail_cache.len(),
            current_presence: self.current_presence.clone(),
        }
    }

    pub fn build_buttons(
        place_id: i64,
        server_type: &str,
        hide_rpc_buttons: bool,
        rpc_launch_data: &str,
        invite_deeplink: &str,
    ) -> Vec<PresenceButton> {
        let mut buttons = Vec::new();
        if !hide_rpc_buttons {
            let show = server_type == "Public"
                || (server_type == "Reserved" && !rpc_launch_data.is_empty());
            if show && !invite_deeplink.is_empty() {
                buttons.push(PresenceButton {
                    label: "Join server".into(),
                    url: invite_deeplink.to_string(),
                });
            }
        }
        buttons.push(PresenceButton {
            label: "See game page".into(),
            url: format!("https://www.roblox.com/games/{}", place_id),
        });
        buttons
    }

    fn cache_lookup(&self, id: u64) -> Option<&str> {
        self.thumbnail_cache
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, u)| u.as_str())
    }

    fn cache_insert(&mut self, id: u64, url: Option<&str>) {
        let Some(u) = url else {
            return;
        };
        if u.is_empty() {
            return;
        }
        if let Some(pos) = self.thumbnail_cache.iter().position(|(k, _)| *k == id) {
            self.thumbnail_cache.remove(pos);
        }
        if self.thumbnail_cache.len() >= THUMBNAIL_CACHE_CAPACITY {
            self.thumbnail_cache.pop_front();
        }
        self.thumbnail_cache.push_back((id, u.to_string()));
    }

    fn push_presence(&mut self) -> bool {
        let Some(ref activity) = self.current_presence else {
            let _ = self.ipc.clear_activity();
            return true;
        };
        if !self.visible {
            return true;
        }
        let payload = activity.to_discord_json();
        self.ipc.set_activity(Some(&payload)).is_ok()
    }

    pub fn set_game(&mut self, input: &GamePresenceInput) -> ProcessRpcResult {
        let mut universe_name = input.universe_name.clone();
        if universe_name.chars().count() < 2 {
            universe_name = format!("{}\u{2800}\u{2800}\u{2800}", universe_name);
        }

        let state = match input.server_type.as_str() {
            "Private" => "In a private server".to_string(),
            "Reserved" => "In a reserved server".to_string(),
            _ => {
                let mut s = format!("by {}", input.creator_name);
                if input.creator_verified {
                    s.push_str(" \u{2611}\u{fe0f}");
                }
                s
            }
        };

        let large_image = if input.large_image_url.is_empty() {
            "roblox".to_string()
        } else {
            input.large_image_url.clone()
        };

        let buttons = Self::build_buttons(
            input.place_id,
            &input.server_type,
            input.hide_rpc_buttons,
            &input.rpc_launch_data,
            &input.invite_deeplink,
        );

        let activity = PresenceActivity {
            details: Some(universe_name),
            state: Some(state),
            timestamps: Some(PresenceTimestamps {
                start: Some(input.time_started_unix),
                end: None,
            }),
            assets: Some(PresenceAssets {
                large_image: Some(large_image),
                large_text: Some(input.universe_name.clone()),
                small_image: Some(input.small_image_key.clone()),
                small_text: Some(input.small_image_text.clone()),
            }),
            buttons,
        };

        self.original_presence = Some(activity.clone());
        self.current_presence = Some(activity);

        let mut res = ProcessRpcResult::default();
        if let Some((msg, mut ctx)) = self.message_queue.pop_front() {
            ctx.implicit_update = false;
            res = self.process_rpc_message(&msg, &ctx);
        }

        res.updated = self.push_presence();
        res
    }

    pub fn clear_game(&mut self) -> bool {
        self.current_presence = None;
        self.original_presence = None;
        self.message_queue.clear();
        self.ipc.clear_activity().is_ok()
    }

    pub fn process_rpc_message(
        &mut self,
        msg: &RpcMessageInput,
        ctx: &RpcContextInput,
    ) -> ProcessRpcResult {
        let mut res = ProcessRpcResult::default();

        if msg.command != "SetRichPresence" && msg.command != "SetLaunchData" {
            return res;
        }

        if self.current_presence.is_none() || self.original_presence.is_none() {
            self.message_queue.push_back((msg.clone(), ctx.clone()));
            res.queued = true;
            return res;
        }

        if msg.command == "SetLaunchData" {
            let btns = Self::build_buttons(
                ctx.place_id,
                &ctx.server_type,
                ctx.hide_rpc_buttons,
                &ctx.rpc_launch_data,
                &ctx.invite_deeplink,
            );
            if let Some(ref mut cur) = self.current_presence {
                cur.buttons = btns;
            }
        } else if msg.command == "SetRichPresence" {
            let parsed: SetRichPresencePayload = match serde_json::from_value(msg.data.clone()) {
                Ok(p) => p,
                Err(e) => {
                    res.warnings
                        .push(format!("Failed to parse SetRichPresence payload: {}", e));
                    return res;
                }
            };

            let orig = self.original_presence.clone().unwrap();
            let mut small_fetch: Option<u64> = None;
            let mut large_fetch: Option<u64> = None;

            if let Some(ref details) = parsed.details {
                if details.chars().count() > 128 {
                    res.warnings
                        .push("Details cannot be longer than 128 characters".into());
                } else if let Some(ref mut cur) = self.current_presence {
                    cur.details = if details == "<reset>" {
                        orig.details.clone()
                    } else {
                        Some(details.clone())
                    };
                }
            }

            if let Some(ref state) = parsed.state {
                if state.chars().count() > 128 {
                    res.warnings
                        .push("State cannot be longer than 128 characters".into());
                } else if let Some(ref mut cur) = self.current_presence {
                    cur.state = if state == "<reset>" {
                        orig.state.clone()
                    } else {
                        Some(state.clone())
                    };
                }
            }

            if let Some(ts_start) = parsed.time_start {
                if let Some(ref mut cur) = self.current_presence {
                    let ts = cur.timestamps.get_or_insert_with(PresenceTimestamps::default);
                    ts.start = if ts_start == 0 {
                        None
                    } else {
                        Some(ts_start as i64)
                    };
                }
            }

            if let Some(ts_end) = parsed.time_end {
                if let Some(ref mut cur) = self.current_presence {
                    let ts = cur.timestamps.get_or_insert_with(PresenceTimestamps::default);
                    ts.end = if ts_end == 0 {
                        None
                    } else {
                        Some(ts_end as i64)
                    };
                }
            }

            if let Some(ref small) = parsed.small_image {
                if !ctx.show_account_on_rpc {
                    if small.clear {
                        if let Some(ref mut cur) = self.current_presence {
                            let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                            assets.small_image = Some(String::new());
                        }
                    } else if small.reset {
                        if let Some(ref mut cur) = self.current_presence {
                            let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                            let orig_assets = orig.assets.as_ref();
                            assets.small_image = orig_assets.and_then(|a| a.small_image.clone());
                            assets.small_text = orig_assets.and_then(|a| a.small_text.clone());
                        }
                    } else {
                        if let Some(asset_id) = small.asset_id {
                            if let Some(cached) = self.cache_lookup(asset_id).map(|s| s.to_string()) {
                                if let Some(ref mut cur) = self.current_presence {
                                    let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                                    assets.small_image = Some(cached);
                                }
                            } else {
                                small_fetch = Some(asset_id);
                            }
                        }
                        if let Some(ref hover) = small.hover_text {
                            if let Some(ref mut cur) = self.current_presence {
                                let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                                assets.small_text = Some(hover.clone());
                            }
                        }
                    }
                }
            }

            if let Some(ref large) = parsed.large_image {
                if large.clear {
                    if let Some(ref mut cur) = self.current_presence {
                        let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                        assets.large_image = Some(String::new());
                    }
                } else if large.reset {
                    if let Some(ref mut cur) = self.current_presence {
                        let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                        let orig_assets = orig.assets.as_ref();
                        assets.large_image = orig_assets.and_then(|a| a.large_image.clone());
                        assets.large_text = orig_assets.and_then(|a| a.large_text.clone());
                    }
                } else {
                    if let Some(asset_id) = large.asset_id {
                        if let Some(cached) = self.cache_lookup(asset_id).map(|s| s.to_string()) {
                            if let Some(ref mut cur) = self.current_presence {
                                let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                                assets.large_image = Some(cached);
                            }
                        } else {
                            large_fetch = Some(asset_id);
                        }
                    }
                    if let Some(ref hover) = large.hover_text {
                        if let Some(ref mut cur) = self.current_presence {
                            let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                            assets.large_text = Some(hover.clone());
                        }
                    }
                }
            }

            res.fetch_small_asset_id = small_fetch;
            res.fetch_large_asset_id = large_fetch;
        }

        if ctx.implicit_update {
            res.updated = self.push_presence();
        }
        res
    }

    pub fn apply_thumbnails(&mut self, input: &ApplyThumbnailsInput) -> bool {
        if let Some(id) = input.small_id {
            self.cache_insert(id, input.small_url.as_deref());
            if let Some(ref mut cur) = self.current_presence {
                let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                assets.small_image = input.small_url.clone();
            }
        }
        if let Some(id) = input.large_id {
            self.cache_insert(id, input.large_url.as_deref());
            if let Some(ref mut cur) = self.current_presence {
                let assets = cur.assets.get_or_insert_with(PresenceAssets::default);
                assets.large_image = input.large_url.clone();
            }
        }
        if input.implicit_update {
            self.push_presence()
        } else {
            true
        }
    }

    pub fn set_visibility(&mut self, visible: bool) -> bool {
        self.visible = visible;
        if visible {
            self.push_presence()
        } else {
            self.ipc.clear_activity().is_ok()
        }
    }

    pub fn update_presence(&mut self) -> bool {
        self.push_presence()
    }
}
