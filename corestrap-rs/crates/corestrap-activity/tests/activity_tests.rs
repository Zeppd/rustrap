use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use corestrap_activity::{ActivityEvent, ActivityParser, ActivityWatcherHandle, ServerType};
use tempfile::TempDir;

#[test]
fn full_session_teleport_rpc_and_disconnect_flow() {
    let mut parser = ActivityParser::new();

    // 1. Join initial public server
    let e1 = parser.feed_line_at(
        "2026-12-26T00:00:01Z [FLog::Output] ! Joining game '11111111-1111-1111-1111-111111111111' place 1818 at 128.116.1.1",
        1000,
    );
    assert!(e1.iter().any(|e| matches!(e, ActivityEvent::GameJoining { data } if data.place_id == 1818)));

    // 2. Universe metadata (public)
    parser.feed_line_at(
        "2026-12-26T00:00:02Z [FLog::GameJoinLoadTime] Report game_join_loadtime: universeid:4242,userid:9999,referral_page:GamesList",
        2000,
    );
    assert_eq!(parser.data.universe_id, 4242);
    assert_eq!(parser.data.user_id, 9999);
    assert_eq!(parser.data.server_type, ServerType::Public);

    // 3. Mismatched UDMUX RCC address is ignored
    let e_bad_udmux = parser.feed_line_at(
        "2026-12-26T00:00:03Z [FLog::Network] UDMUX Address = 198.51.100.5, Port = 1234 | RCC Server Address = 10.0.0.99, Port = 5678",
        3000,
    );
    assert!(!e_bad_udmux.iter().any(|e| matches!(e, ActivityEvent::ServerUdmuxUpdated { .. })));
    assert_eq!(parser.data.machine_address, "128.116.1.1");

    // 4. Matching UDMUX address updates machine_address
    let e_udmux = parser.feed_line_at(
        "2026-12-26T00:00:03Z [FLog::Network] UDMUX Address = 198.51.100.5, Port = 1234 | RCC Server Address = 128.116.1.1, Port = 5678",
        3100,
    );
    assert!(e_udmux.iter().any(|e| matches!(e, ActivityEvent::ServerUdmuxUpdated { machine_address, .. } if machine_address == "198.51.100.5")));

    // 5. Replicator created -> Joined
    let e_join = parser.feed_line_at(
        "2026-12-26T00:00:04Z [FLog::Network] Replicator created: serverId: 198.51.100.5|1234",
        4000,
    );
    assert!(e_join.iter().any(|e| matches!(e, ActivityEvent::GameJoin { .. })));
    assert!(parser.in_game);
    let root_id = parser.data.id;

    // 6. BloxstrapRPC SetLaunchData valid + rate limit + >200 chars rejected
    let e_rpc = parser.feed_line_at(
        r#"2026-12-26T00:00:05Z [FLog::CreatorOutput] [BloxstrapRPC] {"command":"SetLaunchData","data":"lobby-1"}"#,
        5000,
    );
    assert!(e_rpc.iter().any(|e| matches!(e, ActivityEvent::RpcMessage { command, launch_data_updated: Some(d), .. } if command == "SetLaunchData" && d == "lobby-1")));

    // Within 1s -> dropped by rate limiter
    let e_rate = parser.feed_line_at(
        r#"2026-12-26T00:00:05Z [FLog::CreatorOutput] [BloxstrapRPC] {"command":"SetRichPresence","data":{"details":"hi"}}"#,
        5500,
    );
    assert!(!e_rate.iter().any(|e| matches!(e, ActivityEvent::RpcMessage { .. })));

    // >200 chars -> dropped
    let too_long = "x".repeat(201);
    let e_long = parser.feed_line_at(
        &format!(r#"2026-12-26T00:00:08Z [FLog::CreatorOutput] [BloxstrapRPC] {{"command":"SetLaunchData","data":"{}"}}"#, too_long),
        8000,
    );
    assert!(!e_long.iter().any(|e| matches!(e, ActivityEvent::RpcMessage { .. })));

    // Malformed JSON / empty command -> dropped
    let e_bad = parser.feed_line_at(
        r#"2026-12-26T00:00:10Z [FLog::CreatorOutput] [BloxstrapRPC] {"command":"","data":{}}"#,
        10_000,
    );
    assert!(!e_bad.iter().any(|e| matches!(e, ActivityEvent::RpcMessage { .. })));

    // 7. Reserved server teleport marker (JoinTypeId=6)
    parser.feed_line_at(
        r#"2026-12-26T00:00:11Z [FLog::UgcExperienceController] UgcExperienceController: doTeleport: joinScriptUrl=https://example.com?JoinTypeId"%3a6%2cfoo"#,
        11_000,
    );

    // 8. Disconnect moves previous session to history[0]
    let e_leave = parser.feed_line_at(
        "2026-12-26T00:00:12Z [FLog::Network] Time to disconnect replication data: 123",
        12_000,
    );
    assert!(e_leave.iter().any(|e| matches!(e, ActivityEvent::GameLeave { history_count: 1, .. })));
    assert!(!parser.in_game);
    assert_eq!(parser.history.len(), 1);

    // 9. Second join in same universe picks up teleport + reserved + root_activity_id
    parser.feed_line_at(
        "2026-12-26T00:00:13Z [FLog::Output] ! Joining game '22222222-2222-2222-2222-222222222222' place 1919 at 128.116.2.2",
        13_000,
    );
    parser.feed_line_at(
        "2026-12-26T00:00:14Z [FLog::GameJoinLoadTime] Report game_join_loadtime: universeid:4242,userid:9999",
        14_000,
    );
    assert!(parser.data.is_teleport);
    assert_eq!(parser.data.server_type, ServerType::Reserved);
    assert_eq!(parser.data.root_activity_id, Some(root_id));
    assert_eq!(parser.data.root_time_joined_ms, Some(4000));
}

#[test]
fn private_referral_and_cancelled_join_on_app_close() {
    let mut parser = ActivityParser::new();
    parser.feed_line_at(
        "2026-12-26T00:00:01Z [FLog::Output] ! Joining game '33333333-3333-3333-3333-333333333333' place 555 at 10.0.0.5",
        1000,
    );
    assert!(!parser.data.machine_address_valid());
    parser.feed_line_at(
        "2026-12-26T00:00:02Z [FLog::GameJoinLoadTime] Report game_join_loadtime: universeid:777,userid:888,referral_page:RequestPrivateGame",
        2000,
    );
    assert_eq!(parser.data.server_type, ServerType::Private);

    let e_close = parser.feed_line_at(
        "2026-12-26T00:00:03Z [FLog::SingleSurfaceApp] leaveUGCGameInternal",
        3000,
    );
    assert!(e_close.iter().any(|e| matches!(e, ActivityEvent::AppClose { cancelled_join: true })));
    assert_eq!(parser.data.place_id, 0);
}

#[test]
fn tailer_buffers_partial_lines_and_emits_events_in_order() {
    let dir = TempDir::new().unwrap();
    let log_path = dir.path().join("0.600_Player_last.log");
    std::fs::write(&log_path, "").unwrap();

    let events = Arc::new(Mutex::new(Vec::<ActivityEvent>::new()));
    let ev_cb = Arc::clone(&events);

    let mut watcher = ActivityWatcherHandle::new(None, Some(dir.path().to_string_lossy().into_owned()));
    watcher
        .start(move |ev| ev_cb.lock().unwrap().push(ev))
        .unwrap();

    let mut f = std::fs::OpenOptions::new().append(true).open(&log_path).unwrap();
    // Write split line across two flushes
    write!(f, "2026-12-26T00:00:01Z [FLog::Output] ! Joining game ").unwrap();
    f.flush().unwrap();
    std::thread::sleep(Duration::from_millis(120));
    writeln!(f, "'44444444-4444-4444-4444-444444444444' place 9876 at 128.116.5.5").unwrap();
    writeln!(f, "2026-12-26T00:00:02Z [FLog::Network] Replicator created: serverId: 128.116.5.5|1234").unwrap();
    f.flush().unwrap();

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if events.lock().unwrap().iter().any(|e| matches!(e, ActivityEvent::GameJoin { .. })) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    watcher.stop();
    let captured = events.lock().unwrap();
    assert!(captured.iter().any(|e| matches!(e, ActivityEvent::LogOpen { .. })));
    assert!(captured.iter().any(|e| matches!(e, ActivityEvent::GameJoining { data } if data.place_id == 9876)));
    assert!(captured.iter().any(|e| matches!(e, ActivityEvent::GameJoin { .. })));
}

#[test]
fn tailer_skips_stale_existing_log_entries_on_restart() {
    let dir = TempDir::new().unwrap();
    let old_log = dir.path().join("0.751_Player_old_last.log");
    std::fs::write(
        &old_log,
        concat!(
            "2026-12-31T04:11:57Z [FLog::Output] ! Joining game '11111111-1111-1111-1111-111111111111' place 1111 at 128.116.1.1\n",
            "2026-12-31T04:11:58Z [FLog::Network] Replicator created: serverId: 128.116.1.1|1234\n",
            "2026-12-31T04:11:59Z [FLog::Network] Time to disconnect replication data: 123\n",
        ),
    )
    .unwrap();
    // Backdate mtime by 10s so it looks like a log from the previous Roblox session (< 60s old).
    let stale_time = std::time::SystemTime::now() - Duration::from_secs(10);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&old_log)
        .unwrap()
        .set_modified(stale_time)
        .unwrap();

    let events = Arc::new(Mutex::new(Vec::<ActivityEvent>::new()));
    let ev_cb = Arc::clone(&events);

    let mut watcher =
        ActivityWatcherHandle::new(None, Some(dir.path().to_string_lossy().into_owned()));
    watcher
        .start(move |ev| ev_cb.lock().unwrap().push(ev))
        .unwrap();

    // Give tailer time to open the stale log and ensure old events are NOT replayed.
    std::thread::sleep(Duration::from_millis(250));
    {
        let captured = events.lock().unwrap();
        assert!(captured.iter().any(|e| matches!(e, ActivityEvent::LogOpen { .. })));
        assert!(
            !captured.iter().any(|e| matches!(
                e,
                ActivityEvent::GameJoining { .. }
                    | ActivityEvent::GameJoin { .. }
                    | ActivityEvent::GameLeave { .. }
            )),
            "stale pre-existing log entries should not be replayed"
        );
    }

    // Now create a brand-new log file and verify it IS read from the beginning.
    let new_log = dir.path().join("0.751_Player_new_last.log");
    std::fs::write(
        &new_log,
        concat!(
            "2026-12-31T04:12:10Z [FLog::Output] ! Joining game '22222222-2222-2222-2222-222222222222' place 2222 at 128.116.2.2\n",
            "2026-12-31T04:12:11Z [FLog::Network] Replicator created: serverId: 128.116.2.2|1234\n",
        ),
    )
    .unwrap();

    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ActivityEvent::GameJoin { data } if data.place_id == 2222))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    watcher.stop();
    let captured = events.lock().unwrap();
    assert!(captured
        .iter()
        .any(|e| matches!(e, ActivityEvent::GameJoin { data } if data.place_id == 2222)));
    assert!(!captured
        .iter()
        .any(|e| matches!(e, ActivityEvent::GameJoin { data } if data.place_id == 1111)));
}
