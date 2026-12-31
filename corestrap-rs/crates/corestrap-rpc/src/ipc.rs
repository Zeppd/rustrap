use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};
use thiserror::Error;

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("Discord IPC endpoint not found")]
    NotFound,
    #[error("Discord IPC IO error: {0}")]
    Io(#[from] io::Error),
    #[error("Discord IPC JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Invalid Discord IPC frame: {0}")]
    InvalidFrame(String),
}

trait IpcStream: Read + Write + Send {}
impl<T: Read + Write + Send> IpcStream for T {}

pub struct DiscordIpcClient {
    client_id: String,
    custom_endpoint: Option<String>,
    stream: Option<Box<dyn IpcStream>>,
    nonce: AtomicU64,
}

impl DiscordIpcClient {
    pub fn new(client_id: impl Into<String>, custom_endpoint: Option<String>) -> Self {
        Self {
            client_id: client_id.into(),
            custom_endpoint: custom_endpoint.filter(|s| !s.is_empty()),
            stream: None,
            nonce: AtomicU64::new(1),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.stream.is_some()
    }

    pub fn connect(&mut self) -> Result<(), IpcError> {
        if self.stream.is_some() {
            return Ok(());
        }

        let mut stream = self.open_endpoint()?;
        let handshake = json!({
            "v": 1,
            "client_id": self.client_id,
        });
        write_frame(&mut stream, OP_HANDSHAKE, &handshake)?;
        // Best-effort read of READY frame (ignore timeout if mock/client delays)
        let _ = read_frame(&mut stream);
        self.stream = Some(stream);
        Ok(())
    }

    pub fn disconnect(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            let _ = write_frame(&mut stream, OP_CLOSE, &json!({}));
            let _ = stream.flush();
        }
    }

    fn ensure_connected(&mut self) -> Result<(), IpcError> {
        if self.stream.is_none() {
            self.connect()?;
        }
        Ok(())
    }

    fn send_command(&mut self, payload: &Value) -> Result<Option<Value>, IpcError> {
        self.ensure_connected()?;

        let first_try = {
            let s = self.stream.as_mut().unwrap();
            write_frame(s, OP_FRAME, payload).and_then(|()| read_frame_optional(s))
        };

        match first_try {
            Ok(resp) => Ok(resp),
            Err(_) => {
                // Reconnect once if pipe/socket broke (e.g., Discord restarted)
                self.stream = None;
                self.connect()?;
                let s = self.stream.as_mut().unwrap();
                write_frame(s, OP_FRAME, payload)?;
                read_frame_optional(s)
            }
        }
    }

    pub fn set_activity(&mut self, activity: Option<&Value>) -> Result<(), IpcError> {
        let nonce = self.nonce.fetch_add(1, Ordering::SeqCst).to_string();
        let pid = std::process::id();
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": pid,
                "activity": activity.cloned().unwrap_or(Value::Null),
            },
            "nonce": nonce,
        });

        match self.send_command(&payload) {
            Ok(_) => Ok(()),
            Err(e) => {
                self.stream = None;
                Err(e)
            }
        }
    }

    pub fn clear_activity(&mut self) -> Result<(), IpcError> {
        self.set_activity(None)
    }

    #[cfg(windows)]
    fn open_endpoint(&self) -> Result<Box<dyn IpcStream>, IpcError> {
        use std::fs::OpenOptions;

        if let Some(ref custom) = self.custom_endpoint {
            let f = OpenOptions::new().read(true).write(true).open(custom)?;
            return Ok(Box::new(f));
        }

        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{}", i);
            if let Ok(f) = OpenOptions::new().read(true).write(true).open(&path) {
                return Ok(Box::new(f));
            }
        }

        Err(IpcError::NotFound)
    }

    #[cfg(unix)]
    fn open_endpoint(&self) -> Result<Box<dyn IpcStream>, IpcError> {
        use std::os::unix::net::UnixStream;
        use std::path::PathBuf;
        use std::time::Duration;

        let configure = |s: UnixStream| -> Result<Box<dyn IpcStream>, IpcError> {
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
            Ok(Box::new(s))
        };

        if let Some(ref custom) = self.custom_endpoint {
            let s = UnixStream::connect(custom)?;
            return configure(s);
        }

        let mut bases: Vec<PathBuf> = Vec::new();
        for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
            if let Ok(val) = std::env::var(var) {
                if !val.is_empty() {
                    bases.push(PathBuf::from(val));
                }
            }
        }
        bases.push(PathBuf::from("/tmp"));

        let suffixes = [
            "",
            "app/com.discordapp.Discord",
            "snap.discord",
            "snap.discord-canary",
        ];

        for base in bases {
            for suffix in suffixes {
                let dir = if suffix.is_empty() {
                    base.clone()
                } else {
                    base.join(suffix)
                };
                for i in 0..10 {
                    let candidate = dir.join(format!("discord-ipc-{}", i));
                    if candidate.exists() {
                        if let Ok(s) = UnixStream::connect(&candidate) {
                            return configure(s);
                        }
                    }
                }
            }
        }

        Err(IpcError::NotFound)
    }
}

impl Drop for DiscordIpcClient {
    fn drop(&mut self) {
        self.disconnect();
    }
}

pub fn encode_frame(opcode: u32, payload: &Value) -> Result<Vec<u8>, IpcError> {
    let body = serde_json::to_vec(payload)?;
    let mut buf = Vec::with_capacity(8 + body.len());
    buf.extend_from_slice(&opcode.to_le_bytes());
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    buf.extend_from_slice(&body);
    Ok(buf)
}

pub fn write_frame<W: Write + ?Sized>(writer: &mut W, opcode: u32, payload: &Value) -> Result<(), IpcError> {
    let frame = encode_frame(opcode, payload)?;
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

pub fn read_frame<R: Read + ?Sized>(reader: &mut R) -> Result<(u32, Value), IpcError> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 1024 * 1024 {
        return Err(IpcError::InvalidFrame(format!("Frame length too large: {}", len)));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let value: Value = serde_json::from_slice(&body)?;
    Ok((opcode, value))
}

fn read_frame_optional<R: Read + ?Sized>(reader: &mut R) -> Result<Option<Value>, IpcError> {
    match read_frame(reader) {
        Ok((_op, val)) => Ok(Some(val)),
        Err(IpcError::Io(e))
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}
