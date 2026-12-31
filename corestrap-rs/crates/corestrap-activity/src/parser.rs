use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::model::{ActivityEvent, ActivitySnapshot, ServerType};

const GAME_MESSAGE_ENTRY: &str = "[FLog::CreatorOutput] [BloxstrapRPC]";
const GAME_JOINING_ENTRY: &str = "[FLog::Output] ! Joining game";
const GAME_TELEPORTING_ENTRY: &str = "[FLog::UgcExperienceController] UgcExperienceController: doTeleport: joinScriptUrl";
const GAME_JOINING_UNIVERSE_ENTRY: &str = "[FLog::GameJoinLoadTime] Report game_join_loadtime:";
const GAME_JOINING_UDMUX_ENTRY: &str = "[FLog::Network] UDMUX Address = ";
const GAME_JOINED_ENTRY: &str = "[FLog::Network] Replicator created: ";
const GAME_DISCONNECTED_ENTRY: &str = "[FLog::Network] Time to disconnect replication data:";
const GAME_LEAVING_ENTRY: &str = "[FLog::SingleSurfaceApp] leaveUGCGameInternal";

const JOIN_TYPE_NEW_PRIVATE: i32 = 4;
const JOIN_TYPE_SPECIFIC_PRIVATE: i32 = 6;

#[derive(Deserialize)]
struct RawRpcMessage {
    command: Option<String>,
    #[serde(default)]
    data: Value,
}

fn current_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn re_joining() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"! Joining game '([0-9a-f\-]{36})' place ([0-9]+) at ([0-9\.]+)").unwrap())
}

fn re_referral() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"referral_page:([^,]+)").unwrap())
}

fn re_teleport_join_type() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"JoinTypeId"%3a(\d+)%2c"#).unwrap())
}

fn re_universe() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"universeid:([0-9]+).*userid:([0-9]+)").unwrap())
}

fn re_udmux() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"UDMUX Address = ([0-9\.]+), Port = [0-9]+ \| RCC Server Address = ([0-9\.]+), Port = [0-9]+")
            .unwrap()
    })
}

fn re_rpc_message() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[BloxstrapRPC\] (.*)").unwrap())
}

pub struct ActivityParser {
    next_id: u64,
    teleport_marker: bool,
    reserved_teleport_marker: bool,
    last_rpc_ms: Option<i64>,
    pub in_game: bool,
    pub data: ActivitySnapshot,
    /// Ordered newest to oldest, matching ActivityWatcher.cs
    pub history: Vec<ActivitySnapshot>,
}

impl Default for ActivityParser {
    fn default() -> Self {
        Self::new()
    }
}

impl ActivityParser {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            teleport_marker: false,
            reserved_teleport_marker: false,
            last_rpc_ms: None,
            in_game: false,
            data: ActivitySnapshot::default(),
            history: Vec::new(),
        }
    }

    fn alloc_snapshot(&mut self) -> ActivitySnapshot {
        let id = self.next_id;
        self.next_id += 1;
        ActivitySnapshot {
            id,
            ..ActivitySnapshot::default()
        }
    }

    pub fn feed_line(&mut self, entry: &str) -> Vec<ActivityEvent> {
        self.feed_line_at(entry, current_epoch_ms())
    }

    pub fn feed_line_at(&mut self, entry: &str, now_ms: i64) -> Vec<ActivityEvent> {
        let trimmed = entry.trim_end_matches(&['\r', '\n'][..]);
        let mut events = vec![ActivityEvent::LogEntry {
            line: trimmed.to_string(),
        }];

        let Some(space_idx) = trimmed.find(' ') else {
            return events;
        };
        let log_message = &trimmed[space_idx + 1..];

        if log_message.starts_with(GAME_LEAVING_ENTRY) {
            let mut cancelled_join = false;
            if self.data.place_id != 0 && !self.in_game {
                cancelled_join = true;
                self.data = ActivitySnapshot::default();
            }
            events.push(ActivityEvent::AppClose { cancelled_join });
            return events;
        }

        if !self.in_game && self.data.place_id == 0 {
            if log_message.starts_with(GAME_JOINING_ENTRY) {
                let Some(caps) = re_joining().captures(log_message) else {
                    return events;
                };
                let Ok(place_id) = caps[2].parse::<i64>() else {
                    return events;
                };

                let mut snap = self.alloc_snapshot();
                snap.job_id = caps[1].to_string();
                snap.place_id = place_id;
                snap.machine_address = caps[3].to_string();

                if self.teleport_marker {
                    snap.is_teleport = true;
                    self.teleport_marker = false;
                }
                if self.reserved_teleport_marker {
                    snap.server_type = ServerType::Reserved;
                    self.reserved_teleport_marker = false;
                }

                self.in_game = false;
                self.data = snap.clone();
                events.push(ActivityEvent::GameJoining { data: snap });
            }
        } else if !self.in_game && self.data.place_id != 0 {
            if log_message.starts_with(GAME_JOINING_UNIVERSE_ENTRY) {
                let Some(caps) = re_universe().captures(log_message) else {
                    return events;
                };
                let Ok(universe_id) = caps[1].parse::<i64>() else {
                    return events;
                };
                let Ok(user_id) = caps[2].parse::<i64>() else {
                    return events;
                };

                self.data.universe_id = universe_id;
                self.data.user_id = user_id;

                if let Some(ref_caps) = re_referral().captures(log_message) {
                    let referral = ref_caps[1].to_ascii_lowercase();
                    if referral.contains("requestprivategame")
                        || referral.contains("gamedetailpagejshybridevent")
                    {
                        self.data.server_type = ServerType::Private;
                    }
                }

                if let Some(last) = self.history.first() {
                    if self.data.universe_id == last.universe_id && self.data.is_teleport {
                        self.data.root_activity_id = Some(last.root_activity_id.unwrap_or(last.id));
                        self.data.root_time_joined_ms = last.root_time_joined_ms.or(last.time_joined_ms);
                    }
                }
            } else if log_message.starts_with(GAME_JOINING_UDMUX_ENTRY) {
                let Some(caps) = re_udmux().captures(log_message) else {
                    return events;
                };
                if caps[2] != self.data.machine_address {
                    return events;
                }
                let udmux_addr = caps[1].to_string();
                self.data.machine_address = udmux_addr.clone();
                events.push(ActivityEvent::ServerUdmuxUpdated {
                    machine_address: udmux_addr,
                    data: self.data.clone(),
                });
            } else if log_message.starts_with(GAME_JOINED_ENTRY) {
                self.in_game = true;
                self.data.time_joined_ms = Some(now_ms);
                events.push(ActivityEvent::GameJoin {
                    data: self.data.clone(),
                });
            }
        } else if self.in_game && self.data.place_id != 0 {
            if log_message.starts_with(GAME_DISCONNECTED_ENTRY) {
                let mut left = self.data.clone();
                left.time_left_ms = Some(now_ms);
                self.history.insert(0, left.clone());
                self.in_game = false;
                self.data = ActivitySnapshot::default();
                events.push(ActivityEvent::GameLeave {
                    left,
                    history_count: self.history.len(),
                });
            } else if log_message.starts_with(GAME_TELEPORTING_ENTRY) {
                self.teleport_marker = true;
                if let Some(caps) = re_teleport_join_type().captures(log_message) {
                    if let Ok(join_type_id) = caps[1].parse::<i32>() {
                        if join_type_id == JOIN_TYPE_NEW_PRIVATE
                            || join_type_id == JOIN_TYPE_SPECIFIC_PRIVATE
                        {
                            self.reserved_teleport_marker = true;
                        }
                    }
                }
            } else if log_message.starts_with(GAME_MESSAGE_ENTRY) {
                let Some(caps) = re_rpc_message().captures(log_message) else {
                    return events;
                };
                let msg_plain = &caps[1];

                // 1-second rate limit matching ActivityWatcher.cs
                if let Some(last_ms) = self.last_rpc_ms {
                    if now_ms - last_ms <= 1000 {
                        return events;
                    }
                }

                let Ok(raw_msg) = serde_json::from_str::<RawRpcMessage>(msg_plain) else {
                    return events;
                };
                let Some(command) = raw_msg.command else {
                    return events;
                };
                if command.is_empty() {
                    return events;
                }

                let mut launch_data_updated = None;
                if command == "SetLaunchData" {
                    let Some(s) = raw_msg.data.as_str() else {
                        return events;
                    };
                    if s.chars().count() > 200 {
                        return events;
                    }
                    self.data.rpc_launch_data = s.to_string();
                    launch_data_updated = Some(s.to_string());
                }

                self.last_rpc_ms = Some(now_ms);
                events.push(ActivityEvent::RpcMessage {
                    command,
                    data: raw_msg.data,
                    launch_data_updated,
                });
            }
        }

        events
    }
}
