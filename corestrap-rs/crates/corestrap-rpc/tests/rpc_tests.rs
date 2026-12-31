#[cfg(unix)]
mod unix_tests {
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    use corestrap_rpc::{
        read_frame, write_frame, ApplyThumbnailsInput, GamePresenceInput, PresenceManager,
        RpcContextInput, RpcMessageInput, OP_CLOSE, OP_FRAME, OP_HANDSHAKE,
    };
    use serde_json::{json, Value};
    use tempfile::TempDir;

    fn spawn_mock_discord_ipc() -> (TempDir, String, Arc<Mutex<Vec<(u32, Value)>>>) {
        let dir = TempDir::new().unwrap();
        let sock_path = dir.path().join("discord-ipc-test.sock");
        let listener = UnixListener::bind(&sock_path).unwrap();
        let frames = Arc::new(Mutex::new(Vec::<(u32, Value)>::new()));
        let f_store = Arc::clone(&frames);

        thread::spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else { break };
                let f_inner = Arc::clone(&f_store);
                thread::spawn(move || loop {
                    let Ok((op, val)) = read_frame(&mut stream) else {
                        break;
                    };
                    f_inner.lock().unwrap().push((op, val));
                    if op == OP_HANDSHAKE {
                        let _ = write_frame(&mut stream, OP_FRAME, &json!({ "cmd": "DISPATCH", "evt": "READY" }));
                    } else if op == OP_FRAME {
                        let _ = write_frame(&mut stream, OP_FRAME, &json!({ "cmd": "SET_ACTIVITY" }));
                    } else if op == OP_CLOSE {
                        break;
                    }
                });
            }
        });

        (dir, sock_path.to_string_lossy().into_owned(), frames)
    }

    #[test]
    fn handshake_set_game_rpc_overrides_visibility_and_clear() {
        let (_dir, endpoint, frames) = spawn_mock_discord_ipc();
        let mut mgr = PresenceManager::new("1005469189907173486", Some(endpoint));

        // Queue a message before set_game
        let queued = mgr.process_rpc_message(
            &RpcMessageInput {
                command: "SetRichPresence".into(),
                data: json!({ "state": "In lobby" }),
            },
            &RpcContextInput::default(),
        );
        assert!(queued.queued);
        assert_eq!(mgr.get_state().queued_messages, 1);

        mgr.connect().unwrap();
        let set_res = mgr.set_game(&GamePresenceInput {
            place_id: 1818,
            universe_name: "A".into(), // < 2 chars should be padded with \u{2800}\u{2800}\u{2800}
            creator_name: "Roblox".into(),
            creator_verified: true,
            server_type: "Public".into(),
            time_started_unix: 1700000000,
            large_image_url: "https://tr.rbxcdn.com/icon.png".into(),
            small_image_key: "roblox".into(),
            small_image_text: "Roblox".into(),
            hide_rpc_buttons: false,
            show_account_on_rpc: false,
            rpc_launch_data: String::new(),
            invite_deeplink: "roblox://experiences/start?placeId=1818&gameInstanceId=abc".into(),
        });
        assert!(set_res.updated);

        let snap = mgr.get_state();
        let cur = snap.current_presence.unwrap();
        assert_eq!(cur.details.as_deref(), Some("A\u{2800}\u{2800}\u{2800}"));
        assert_eq!(cur.state.as_deref(), Some("In lobby")); // applied from queue
        assert_eq!(cur.buttons.len(), 2);

        // Enforce 128-char guard + reset + thumbnail fetch + show_account smallImage guard
        let long_str = "x".repeat(129);
        let r1 = mgr.process_rpc_message(
            &RpcMessageInput {
                command: "SetRichPresence".into(),
                data: json!({
                    "details": long_str,
                    "state": "<reset>",
                    "timeStart": 0,
                    "smallImage": { "assetId": 1001, "hoverText": "badge" },
                    "largeImage": { "assetId": 2002, "hoverText": "map" }
                }),
            },
            &RpcContextInput {
                show_account_on_rpc: false,
                implicit_update: true,
                ..RpcContextInput::default()
            },
        );
        assert_eq!(r1.warnings.len(), 1);
        assert_eq!(r1.fetch_small_asset_id, Some(1001));
        assert_eq!(r1.fetch_large_asset_id, Some(2002));
        let cur2 = mgr.get_state().current_presence.unwrap();
        assert_eq!(cur2.state.as_deref(), Some("by Roblox \u{2611}\u{fe0f}"));
        assert_eq!(cur2.timestamps.unwrap().start, None);

        // show_account_on_rpc=true should skip smallImage override
        let r_guard = mgr.process_rpc_message(
            &RpcMessageInput {
                command: "SetRichPresence".into(),
                data: json!({ "smallImage": { "assetId": 9999 } }),
            },
            &RpcContextInput {
                show_account_on_rpc: true,
                implicit_update: false,
                ..RpcContextInput::default()
            },
        );
        assert_eq!(r_guard.fetch_small_asset_id, None);

        // Apply thumbnails and verify cache eviction at capacity 20
        assert!(mgr.apply_thumbnails(&ApplyThumbnailsInput {
            small_id: Some(1001),
            small_url: Some("https://cdn/1001.png".into()),
            large_id: Some(2002),
            large_url: Some("https://cdn/2002.png".into()),
            implicit_update: true,
        }));
        for id in 3000u64..3025u64 {
            mgr.apply_thumbnails(&ApplyThumbnailsInput {
                small_id: Some(id),
                small_url: Some(format!("https://cdn/{}.png", id)),
                large_id: None,
                large_url: None,
                implicit_update: false,
            });
        }
        assert_eq!(mgr.get_state().thumbnail_cache_len, 20);

        // Visibility toggle and clear_game
        assert!(mgr.set_visibility(false));
        assert!(mgr.set_visibility(true));
        assert!(mgr.clear_game());
        assert!(mgr.get_state().current_presence.is_none());

        drop(mgr);
        std::thread::sleep(std::time::Duration::from_millis(50));

        let recorded = frames.lock().unwrap();
        assert!(recorded.iter().any(|(op, v)| *op == OP_HANDSHAKE && v["client_id"] == "1005469189907173486"));
        assert!(recorded.iter().any(|(op, v)| *op == OP_FRAME && v["cmd"] == "SET_ACTIVITY" && v["args"]["activity"].is_object()));
        assert!(recorded.iter().any(|(op, v)| *op == OP_FRAME && v["cmd"] == "SET_ACTIVITY" && v["args"]["activity"].is_null()));
    }
}
