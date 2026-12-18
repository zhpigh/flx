//! Wave 63 zero-mock CLI E2E test for `flxctl transfer offer|accept|chunk|status|list|cancel`
//! against a live `0600` UDS daemon.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::{ChunkMacFields, DaemonConfig, sha256_hex, sign_chunk_mac, start_daemon};
use flx_mesh::encode_hex;
use serde_json::Value;

async fn sign_chunk(
    handle: &flx_daemon::DaemonHandle,
    tid: &str,
    local_peer: &str,
    exp: u64,
    idx: u32,
    off: u64,
    data: &[u8],
) -> (String, String) {
    let sha = sha256_hex(data);
    let circles = handle.runtime.wave31.circles.read().await;
    let mac = sign_chunk_mac(
        &circles,
        &ChunkMacFields {
            circle_id: "personal",
            transfer_id: tid,
            sender_peer_id: local_peer,
            chunk_index: idx,
            offset: off,
            len: data.len() as u32,
            chunk_sha256: &sha,
            expires_at_ms: exp,
        },
    )
    .unwrap();
    (sha, encode_hex(&mac))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flxctl_transfer_cli_offer_accept_chunk_status_list_cancel_e2e() {
    let dir = std::env::temp_dir().join(format!(
        "flx-w63-cli-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let src_dir = dir.join("src");
    let dest_dir = dir.join("dest");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dest_dir).unwrap();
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
        .add_peer("personal", "peer-cli-recv", "macbook", &human)
        .unwrap();
    let local_peer = handle
        .runtime
        .mesh
        .read()
        .await
        .identity()
        .node_id()
        .to_string();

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

    // 1. Offer from a real local source file (2 chunks: 100B + 50B).
    let payload: Vec<u8> = (0..150u8).map(|i| i.wrapping_mul(13) ^ 0x55).collect();
    let src_file = src_dir.join("artifact.bin");
    fs::write(&src_file, &payload).unwrap();

    let (rc_off, r_off) = run(
        &[
            "transfer",
            "offer",
            "--peer",
            "peer-cli-recv",
            "--source-path",
            src_file.to_str().unwrap(),
            "--chunk-size",
            "100",
            "--ttl",
            "600",
        ],
        None,
    );
    assert_eq!(rc_off, 0, "{r_off:?}");
    assert_eq!(r_off["code"], "OK");
    let tid = r_off["facts"]["transfer_id"].as_str().unwrap().to_string();
    let exp = r_off["facts"]["expires_at_ms"].as_u64().unwrap();

    // 2. Accept into dest_dir.
    let (rc_acc, r_acc) = run(
        &[
            "transfer",
            "accept",
            "--id",
            &tid,
            "--dest-dir",
            dest_dir.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(rc_acc, 0, "{r_acc:?}");
    assert_eq!(r_acc["facts"]["state"], "active");

    // 3. Submit chunk 0 via `--data-file --raw` and chunk 1 via `--stdin --raw`.
    let c0_path = dir.join("chunk0.raw");
    fs::write(&c0_path, &payload[0..100]).unwrap();
    let (sha0, mac0) = sign_chunk(&handle, &tid, &local_peer, exp, 0, 0, &payload[0..100]).await;
    let (rc_c0, r_c0) = run(
        &[
            "transfer",
            "chunk",
            "--id",
            &tid,
            "--index",
            "0",
            "--offset",
            "0",
            "--data-file",
            c0_path.to_str().unwrap(),
            "--raw",
            "--sha256",
            &sha0,
            "--circle-mac",
            &mac0,
        ],
        None,
    );
    assert_eq!(rc_c0, 0, "{r_c0:?}");
    assert_eq!(r_c0["facts"]["received_chunks"], 1);
    assert_eq!(r_c0["facts"]["completed"], false);

    // Symlink --data-file must fail closed (O_NOFOLLOW).
    #[cfg(unix)]
    {
        let sym_chunk = dir.join("chunk0-sym.raw");
        std::os::unix::fs::symlink(&c0_path, &sym_chunk).unwrap();
        let (rc_sym, r_sym) = run(
            &[
                "transfer",
                "chunk",
                "--id",
                &tid,
                "--index",
                "1",
                "--offset",
                "100",
                "--data-file",
                sym_chunk.to_str().unwrap(),
                "--raw",
                "--circle-mac",
                &mac0,
            ],
            None,
        );
        assert_eq!(rc_sym, 2, "{r_sym:?}");
        assert_eq!(r_sym["code"], "INVALID_ARGUMENT");
    }

    let (sha1, mac1) =
        sign_chunk(&handle, &tid, &local_peer, exp, 1, 100, &payload[100..150]).await;
    let (rc_c1, r_c1) = run(
        &[
            "transfer",
            "chunk",
            "--id",
            &tid,
            "--index",
            "1",
            "--offset",
            "100",
            "--stdin",
            "--raw",
            "--sha256",
            &sha1,
            "--circle-mac",
            &mac1,
        ],
        Some(&payload[100..150]),
    );
    assert_eq!(rc_c1, 0, "{r_c1:?}");
    assert_eq!(r_c1["facts"]["completed"], true);
    assert_eq!(r_c1["facts"]["state"], "completed");
    assert_eq!(fs::read(dest_dir.join("artifact.bin")).unwrap(), payload);

    // 4. Status + List verify completed transfer.
    let (rc_st, r_st) = run(&["transfer", "status", "--id", &tid], None);
    assert_eq!(rc_st, 0, "{r_st:?}");
    assert_eq!(r_st["facts"]["state"], "completed");

    let (rc_ls, r_ls) = run(
        &["transfer", "list", "--state", "completed", "--limit", "10"],
        None,
    );
    assert_eq!(rc_ls, 0, "{r_ls:?}");
    assert_eq!(r_ls["facts"]["count"], 1);

    // 5. Offer + Accept + Cancel a second transfer and verify `.flx-part.*` cleanup.
    let (rc_o2, r_o2) = run(
        &[
            "transfer",
            "offer",
            "--peer",
            "peer-cli-recv",
            "--file-name",
            "cancel-me.bin",
            "--total-bytes",
            "128",
            "--chunk-size",
            "64",
            "--sha256",
            &sha256_hex(&[0u8; 128]),
        ],
        None,
    );
    assert_eq!(rc_o2, 0, "{r_o2:?}");
    let tid2 = r_o2["facts"]["transfer_id"].as_str().unwrap().to_string();
    assert_eq!(
        run(
            &[
                "transfer",
                "accept",
                "--id",
                &tid2,
                "--dest-dir",
                dest_dir.to_str().unwrap()
            ],
            None
        )
        .0,
        0
    );
    let (rc_can, r_can) = run(
        &["transfer", "cancel", "--id", &tid2, "--reason", "cli_abort"],
        None,
    );
    assert_eq!(rc_can, 0, "{r_can:?}");
    assert_eq!(r_can["facts"]["state"], "canceled");
    assert_eq!(r_can["facts"]["part_removed"], true);

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
