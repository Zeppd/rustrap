use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ServerType {
    #[default]
    Public,
    Private,
    Reserved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ActivitySnapshot {
    pub id: u64,
    pub universe_id: i64,
    pub place_id: i64,
    pub job_id: String,
    pub user_id: i64,
    pub machine_address: String,
    pub is_teleport: bool,
    pub server_type: ServerType,
    pub time_joined_ms: Option<i64>,
    pub time_left_ms: Option<i64>,
    pub rpc_launch_data: String,
    pub root_activity_id: Option<u64>,
    pub root_time_joined_ms: Option<i64>,
}

impl ActivitySnapshot {
    pub fn machine_address_valid(&self) -> bool {
        !self.machine_address.is_empty() && !self.machine_address.starts_with("10.")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ActivityEvent {
    LogOpen {
        log_location: String,
    },
    LogEntry {
        line: String,
    },
    GameJoining {
        data: ActivitySnapshot,
    },
    ServerUdmuxUpdated {
        machine_address: String,
        data: ActivitySnapshot,
    },
    GameJoin {
        data: ActivitySnapshot,
    },
    GameLeave {
        left: ActivitySnapshot,
        history_count: usize,
    },
    AppClose {
        cancelled_join: bool,
    },
    RpcMessage {
        command: String,
        data: Value,
        launch_data_updated: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityState {
    pub in_game: bool,
    pub log_location: Option<String>,
    pub data: ActivitySnapshot,
    pub history: Vec<ActivitySnapshot>,
}
