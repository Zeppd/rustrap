use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use crate::model::{ActivityEvent, ActivityState};
use crate::parser::ActivityParser;

fn open_shared_read(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
        opts.share_mode(7);
    }
    opts.open(path)
}

fn find_newest_player_log(log_dir: &Path, max_age: Duration) -> Option<(SystemTime, PathBuf)> {
    let entries = fs::read_dir(log_dir).ok()?;
    let now = SystemTime::now();
    let mut candidates: Vec<(SystemTime, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !name.contains("player")
            || !name.ends_with(".log")
            || name.contains("crashhandler")
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let ts = meta
            .modified()
            .or_else(|_| meta.created())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        candidates.push((ts, path));
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    let (newest_ts, newest_path) = candidates.into_iter().next()?;
    let age = now.duration_since(newest_ts).unwrap_or(Duration::ZERO);
    if age <= max_age {
        Some((newest_ts, newest_path))
    } else {
        None
    }
}

pub struct ActivityWatcherHandle {
    log_file: Option<PathBuf>,
    log_dir: Option<PathBuf>,
    parser: Arc<Mutex<ActivityParser>>,
    log_location: Arc<Mutex<Option<String>>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl ActivityWatcherHandle {
    pub fn new(log_file: Option<String>, log_dir: Option<String>) -> Self {
        let lf = log_file.filter(|s| !s.is_empty()).map(PathBuf::from);
        let ld = log_dir.filter(|s| !s.is_empty()).map(PathBuf::from);
        let initial_loc = lf.as_ref().map(|p| p.to_string_lossy().into_owned());

        Self {
            log_file: lf,
            log_dir: ld,
            parser: Arc::new(Mutex::new(ActivityParser::new())),
            log_location: Arc::new(Mutex::new(initial_loc)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            worker: None,
        }
    }

    pub fn feed_line(&self, line: &str) -> Vec<ActivityEvent> {
        let mut p = self.parser.lock().unwrap();
        p.feed_line(line)
    }

    pub fn get_state(&self) -> ActivityState {
        let p = self.parser.lock().unwrap();
        let loc = self.log_location.lock().unwrap().clone();
        ActivityState {
            in_game: p.in_game,
            log_location: loc,
            data: p.data.clone(),
            history: p.history.clone(),
        }
    }

    pub fn start<F>(&mut self, callback: F) -> Result<(), String>
    where
        F: Fn(ActivityEvent) + Send + Sync + 'static,
    {
        if self.worker.is_some() {
            return Err("ActivityWatcher is already running".into());
        }

        self.stop_flag.store(false, Ordering::SeqCst);

        let log_file = self.log_file.clone();
        let log_dir = self.log_dir.clone();
        let parser = Arc::clone(&self.parser);
        let log_location = Arc::clone(&self.log_location);
        let stop_flag = Arc::clone(&self.stop_flag);

        let handle = thread::Builder::new()
            .name("corestrap-activity-tailer".into())
            .spawn(move || {
                let is_dir_mode = log_file.is_none();
                let watcher_started_at = SystemTime::now();
                let (mut current_ts, mut target_path): (SystemTime, PathBuf) = match log_file {
                    Some(p) => (SystemTime::now(), p),
                    None => {
                        let Some(ref dir) = log_dir else {
                            return;
                        };
                        loop {
                            if stop_flag.load(Ordering::SeqCst) {
                                return;
                            }
                            if dir.exists() {
                                if let Some((ts, found)) =
                                    find_newest_player_log(dir, Duration::from_secs(60))
                                {
                                    break (ts, found);
                                }
                            }
                            thread::sleep(Duration::from_millis(250));
                        }
                    }
                };

                let loc_str = target_path.to_string_lossy().into_owned();
                *log_location.lock().unwrap() = Some(loc_str.clone());
                callback(ActivityEvent::LogOpen { log_location: loc_str });

                let mut file = loop {
                    if stop_flag.load(Ordering::SeqCst) {
                        return;
                    }
                    match open_shared_read(&target_path) {
                        Ok(f) => break f,
                        Err(_) => thread::sleep(Duration::from_millis(100)),
                    }
                };

                // In directory mode, if the initial log file already existed before the watcher
                // started (e.g. quick Roblox/Rustrap restart within 60s), seek to EOF so stale
                // GameJoin/GameLeave/RPC events from the previous session are not replayed.
                if is_dir_mode {
                    let stale_cutoff = watcher_started_at
                        .checked_sub(Duration::from_secs(2))
                        .unwrap_or(SystemTime::UNIX_EPOCH);
                    if current_ts < stale_cutoff {
                        let _ = file.seek(SeekFrom::End(0));
                    }
                }

                let mut pending = Vec::<u8>::new();
                let mut read_buf = [0u8; 8192];
                let mut idle_ticks: u32 = 0;

                while !stop_flag.load(Ordering::SeqCst) {
                    match file.read(&mut read_buf) {
                        Ok(0) => {
                            idle_ticks = idle_ticks.saturating_add(1);
                            // Periodically check if Roblox created a newer Player log file
                            if is_dir_mode && idle_ticks >= 15 {
                                idle_ticks = 0;
                                if let Some(ref dir) = log_dir {
                                    if let Some((newest_ts, newest_path)) =
                                        find_newest_player_log(dir, Duration::from_secs(60))
                                    {
                                        if newest_path != target_path && newest_ts > current_ts {
                                            if let Ok(new_file) = open_shared_read(&newest_path) {
                                                current_ts = newest_ts;
                                                target_path = newest_path;
                                                file = new_file;
                                                pending.clear();
                                                let loc_str =
                                                    target_path.to_string_lossy().into_owned();
                                                *log_location.lock().unwrap() =
                                                    Some(loc_str.clone());
                                                callback(ActivityEvent::LogOpen {
                                                    log_location: loc_str,
                                                });
                                                continue;
                                            }
                                        }
                                    }
                                }
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                        Ok(n) => {
                            idle_ticks = 0;
                            pending.extend_from_slice(&read_buf[..n]);
                            while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                                let line_bytes: Vec<u8> = pending.drain(..=pos).collect();
                                let line_str = String::from_utf8_lossy(&line_bytes);
                                let events = {
                                    let mut p = parser.lock().unwrap();
                                    p.feed_line(&line_str)
                                };
                                for ev in events {
                                    callback(ev);
                                }
                            }
                        }
                        Err(_) => {
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;

        self.worker = Some(handle);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ActivityWatcherHandle {
    fn drop(&mut self) {
        self.stop();
    }
}
