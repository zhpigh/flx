//! Wave 65 zero-mock CLI E2E test for `flxctl stream open|send|recv|close|status`
//! against a live `0600` UDS daemon.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::{
    DaemonConfig, StreamFrameMacFields, StreamLane, decode_strict_base64, sign_stream_frame_mac,
    start_daemon,
};
use flx_mesh::encode_hex;
use serde_json::Value;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flxctl_stream_cli_open_send_recv_status_close_e2e() {
    let dir = std::env::temp_dir().join(format!(
        "flx-w65-cli-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    let human = Actor::Human("owner".into());
    handle
        .runtime
        .wave31
        .circles
        .write()
        .await
        .add_peer("personal", "peer-cli-stream", "macbook", &human)
        .unwrap();

    let bin = env!("CARGO_BIN_EXE_flxctl");
    let run = |extra: &[&str], stdin_bytes: Option<&[u8]>| -> (i32, Value) {
        let mut cmd = Command::new(bin);
        cmd.args([
            "--socket",
            sock.to_str().unwrap(),
            "--token-file",
            tok.to_str().unwrap(),
            "--json",
        ])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        if stdin_bytes.is_some() {
            cmd.stdin(Stdio::piped());
        }
        let mut child = cmd.spawn().expect("spawn flxctl");
        if let Some(bytes) = stdin_bytes {
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(bytes)
                .expect("write stdin");
        }
        let out = child.wait_with_output().expect("wait flxctl");
        let code = out.status.code().unwrap_or(-1);
        let parsed: Value = serde_json::from_slice(&out.stdout).expect("valid JSON envelope");
        (code, parsed)
    };

    // 1. Open stream.
    let (rc_open, r_open) = run(
        &[
            "stream",
            "open",
            "--peer",
            "peer-cli-stream",
            "--owner-app",
            "sen",
            "--ttl",
            "600",
        ],
        None,
    );
    assert_eq!(rc_open, 0, "{r_open:?}");
    assert_eq!(r_open["code"], "OK");
    let sid = r_open["facts"]["stream_id"].as_str().unwrap().to_string();

    // 2. Send realtime_av frame via --payload-file --raw.
    let av_raw = [0x11u8, 0x22, 0x33, 0x44, 0x55];
    let av_path = dir.join("av.bin");
    fs::write(&av_path, av_raw).unwrap();
    let (rc_s1, r_s1) = run(
        &[
            "stream",
            "send",
            "--id",
            &sid,
            "--lane",
            "realtime_av",
            "--seq",
            "1",
            "--payload-file",
            av_path.to_str().unwrap(),
            "--raw",
            "--max-age-ms",
            "10000",
        ],
        None,
    );
    assert_eq!(rc_s1, 0, "{r_s1:?}");
    assert_eq!(r_s1["facts"]["payload_bytes"], 5);
    assert_eq!(r_s1["facts"]["circle_mac"].as_str().unwrap().len(), 64);

    // Symlink --payload-file MUST fail closed (O_NOFOLLOW).
    #[cfg(unix)]
    {
        let sym_path = dir.join("av-link.bin");
        std::os::unix::fs::symlink(&av_path, &sym_path).unwrap();
        let (rc_sym, r_sym) = run(
            &[
                "stream",
                "send",
                "--id",
                &sid,
                "--lane",
                "realtime_av",
                "--seq",
                "2",
                "--payload-file",
                sym_path.to_str().unwrap(),
                "--raw",
            ],
            None,
        );
        assert_eq!(rc_sym, 2, "{r_sym:?}");
        assert_eq!(r_sym["code"], "INVALID_ARGUMENT");
    }

    // 3. Send signaling frame via --stdin --raw (higher priority than realtime_av).
    let sig_raw = [0x99u8, 0xaa, 0xbb];
    let (rc_s2, r_s2) = run(
        &[
            "stream",
            "send",
            "--id",
            &sid,
            "--lane",
            "signaling",
            "--seq",
            "2",
            "--stdin",
            "--raw",
            "--max-age-ms",
            "10000",
        ],
        Some(&sig_raw),
    );
    assert_eq!(rc_s2, 0, "{r_s2:?}");

    // 4. Send verified inbound control_tunnel frame via CLI (--direction inbound --circle-mac).
    let ctrl_b64 = flx_daemon::encode_standard_base64(b"ctrl-in");
    let exp_ms = r_open["facts"]["expires_at_ms"].as_u64().unwrap();
    let ctrl_mac = {
        let circles = handle.runtime.wave31.circles.read().await;
        encode_hex(
            &sign_stream_frame_mac(
                &circles,
                &StreamFrameMacFields {
                    circle_id: "personal",
                    stream_id: &sid,
                    sender_peer_id: "peer-cli-stream",
                    lane: StreamLane::ControlTunnel,
                    seq: 3,
                    expires_at_ms: exp_ms,
                    payload_b64: &ctrl_b64,
                },
            )
            .unwrap(),
        )
    };
    let (rc_s3, r_s3) = run(
        &[
            "stream",
            "send",
            "--id",
            &sid,
            "--lane",
            "control_tunnel",
            "--seq",
            "3",
            "--payload-b64",
            &ctrl_b64,
            "--direction",
            "inbound",
            "--sender-peer-id",
            "peer-cli-stream",
            "--circle-mac",
            &ctrl_mac,
        ],
        None,
    );
    assert_eq!(rc_s3, 0, "{r_s3:?}");
    assert_eq!(r_s3["facts"]["direction"], "inbound");

    // 5. Recv verifies strict priority: signaling -> control_tunnel -> realtime_av.
    let (rc_r, r_r) = run(&["stream", "recv", "--id", &sid, "--limit", "16"], None);
    assert_eq!(rc_r, 0, "{r_r:?}");
    assert_eq!(r_r["facts"]["count"], 3);
    let frames = r_r["facts"]["frames"].as_array().unwrap();
    assert_eq!(frames[0]["lane"], "signaling");
    assert_eq!(
        decode_strict_base64(frames[0]["payload_b64"].as_str().unwrap()).unwrap(),
        sig_raw
    );
    assert_eq!(frames[1]["lane"], "control_tunnel");
    assert_eq!(frames[2]["lane"], "realtime_av");
    assert_eq!(
        decode_strict_base64(frames[2]["payload_b64"].as_str().unwrap()).unwrap(),
        av_raw
    );

    // 6. Status (single + global) & idempotent close.
    let (rc_st1, r_st1) = run(&["stream", "status", "--id", &sid], None);
    assert_eq!(rc_st1, 0, "{r_st1:?}");
    assert_eq!(r_st1["facts"]["dequeued_frames"], 3);

    let (rc_st2, r_st2) = run(&["stream", "status"], None);
    assert_eq!(rc_st2, 0, "{r_st2:?}");
    assert_eq!(r_st2["facts"]["active_streams"], 1);

    let (rc_cl, r_cl) = run(
        &["stream", "close", "--id", &sid, "--reason", "cli_done"],
        None,
    );
    assert_eq!(rc_cl, 0, "{r_cl:?}");
    assert_eq!(r_cl["facts"]["state"], "closed");
    assert_eq!(r_cl["facts"]["already_closed"], false);

    let (rc_cl2, r_cl2) = run(&["stream", "close", "--id", &sid], None);
    assert_eq!(rc_cl2, 0, "{r_cl2:?}");
    assert_eq!(r_cl2["facts"]["already_closed"], true);

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
