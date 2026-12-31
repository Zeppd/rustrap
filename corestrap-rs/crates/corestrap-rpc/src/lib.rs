pub mod ipc;
pub mod presence;

pub use ipc::{encode_frame, read_frame, write_frame, DiscordIpcClient, IpcError, OP_CLOSE, OP_FRAME, OP_HANDSHAKE};
pub use presence::{
    ApplyThumbnailsInput, GamePresenceInput, PresenceActivity, PresenceAssets, PresenceButton,
    PresenceManager, PresenceTimestamps, ProcessRpcResult, RpcContextInput, RpcMessageInput,
    RpcStateSnapshot,
};
