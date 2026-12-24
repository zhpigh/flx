//! Wave 59 zero-mock CLI E2E test for `flxctl sync send|recv|ack|status` against a live UDS daemon.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use flx_core::Actor;
use flx_daemon::{
    DaemonConfig, EnvelopeMacFields, RemoteSyncEnvelope, compute_envelope_mac_input,
    decode_strict_base64, encode_standard_base64, start_daemon,
};
use serde_json::Value;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flxctl_sync_cli_file_stdin_recv_ack_status_e2e() {
    let dir = std::env::temp_dir().join(format!(
        "flx-w59-cli-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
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
        .add_peer("personal", "peer-cli-1", "macbook", &human)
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

    // 1. Send via --ciphertext-file (base64 file; avoids argv exposure).
    let raw_file_payload: Vec<u8> = (0..256u16).map(|b| b as u8).collect();
    let b64_file_path = dir.join("cipher.b64");
    std::fs::write(
        &b64_file_path,
        format!("{}\n", encode_standard_base64(&raw_file_payload)),
    )
    .unwrap();

    let (rc1, r1) = run(
        &[
            "sync",
            "send",
            "--topic",
            "emo.people.v1",
            "--msg-id",
            "cli-file-1",
            "--ciphertext-file",
            b64_file_path.to_str().unwrap(),
            "--ttl",
            "600",
        ],
        None,
    );
    assert_eq!(rc1, 0, "{r1:?}");
    assert_eq!(r1["code"], "OK");
    assert_eq!(r1["facts"]["ciphertext_bytes"], 256);
    assert_eq!(r1["facts"]["queued_peers"][0], "peer-cli-1");

    // 2. Send arbitrary binary bytes via stdin + --raw.
    let raw_stdin_payload = [0x00u8, 0xff, 0xfe, 0x80, 0x42, 0x99, 0x01];
    let (rc2, r2) = run(
        &[
            "sync",
            "send",
            "--topic",
            "ori.clipboard.v1",
            "--msg-id",
            "cli-stdin-1",
            "--stdin",
            "--raw",
        ],
        Some(&raw_stdin_payload),
    );
    assert_eq!(rc2, 0, "{r2:?}");
    assert_eq!(r2["code"], "OK");
    assert_eq!(r2["facts"]["ciphertext_bytes"], raw_stdin_payload.len());

    // 3. Symlink --ciphertext-file must fail closed (O_NOFOLLOW).
    #[cfg(unix)]
    {
        let link_path = dir.join("cipher-link.b64");
        std::os::unix::fs::symlink(&b64_file_path, &link_path).unwrap();
        let (rc_sym, r_sym) = run(
            &[
                "sync",
                "send",
                "--topic",
                "emo.people.v1",
                "--msg-id",
                "cli-sym-1",
                "--ciphertext-file",
                link_path.to_str().unwrap(),
            ],
            None,
        );
        assert_eq!(rc_sym, 2, "{r_sym:?}");
        assert_eq!(r_sym["code"], "INVALID_ARGUMENT");
    }

    // 4. Loopback-ingest outbox packet into inbox, then verify flxctl sync recv / ack / status.
    let packets = handle
        .runtime
        .sync_pipe
        .take_outbox_packets("personal", "ori.clipboard.v1")
        .await;
    assert_eq!(packets.len(), 1);
    {
        let circles = handle.runtime.wave31.circles.read().await;
        let mac_in = compute_envelope_mac_input(&EnvelopeMacFields {
            circle_id: &packets[0].circle_id,
            topic: &packets[0].topic,
            sender_peer_id: "peer-cli-1",
            msg_id: &packets[0].msg_id,
            epoch: packets[0].epoch,
            wire_seq: Some(packets[0].wire_seq),
            expires_at_ms: packets[0].expires_at_ms,
            ciphertext_b64: packets[0].ciphertext.as_b64_str(),
        });
        let mac = circles
            .authenticate_circle_frame(&packets[0].circle_id, &mac_in)
            .unwrap();
        handle
            .runtime
            .sync_pipe
            .ingest_remote_envelope(
                &circles,
                RemoteSyncEnvelope {
                    topic: packets[0].topic.clone(),
                    circle_id: packets[0].circle_id.clone(),
                    sender_peer_id: "peer-cli-1".into(),
                    msg_id: packets[0].msg_id.clone(),
                    epoch: packets[0].epoch,
                    ciphertext_b64: packets[0].ciphertext.as_b64_str().to_string(),
                    ttl_sec: Some(600),
                    received_at_ms: None,
                    expires_at_ms: Some(packets[0].expires_at_ms),
                    wire_seq: Some(packets[0].wire_seq),
                    circle_mac: Some(mac),
                },
            )
            .await
            .unwrap();
    }

    let (rc3, r3) = run(&["sync", "recv", "--topic", "ori.clipboard.v1"], None);
    assert_eq!(rc3, 0, "{r3:?}");
    assert_eq!(r3["facts"]["count"], 1);
    let recv_b64 = r3["facts"]["envelopes"][0]["ciphertext_b64"]
        .as_str()
        .unwrap();
    assert_eq!(decode_strict_base64(recv_b64).unwrap(), raw_stdin_payload);

    let (rc4, r4) = run(
        &[
            "sync",
            "ack",
            "--topic",
            "ori.clipboard.v1",
            "--up-to-seq",
            "1",
        ],
        None,
    );
    assert_eq!(rc4, 0, "{r4:?}");
    assert_eq!(r4["facts"]["acked_count"], 1);
    assert_eq!(r4["facts"]["remaining_inbox"], 0);

    let (rc5, r5) = run(&["sync", "status"], None);
    assert_eq!(rc5, 0, "{r5:?}");
    assert_eq!(r5["facts"]["sync_epoch"], 1);
    assert_eq!(r5["facts"]["active_peers"], 1);
    assert_eq!(r5["facts"]["topic_count"], 2);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
