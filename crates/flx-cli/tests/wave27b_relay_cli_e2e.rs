// SPDX-License-Identifier: Apache-2.0
//! Wave 27B live CLI integration tests for `flxctl relay`:
//! - Verifies structured JSON readiness event with `--max-peers` & `--idle-timeout-secs`
//! - Verifies real ChaCha20-Poly1305 E2EE ciphertext forwarding via `DerpRelayClient`
//! - Verifies `--max-peers` peer quota enforcement
//! - Verifies SIGTERM & SIGINT graceful shutdown completes in < 500ms with exit 0
//! - Verifies invalid CLI flag negative controls exit with code 2 & `INVALID_ARGUMENT`

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use flx_mesh::{DerpClientState, DerpRelayClient};
use serde_json::Value;

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[cfg(unix)]
fn send_signal(pid: u32, sig: &str) {
    let rc = Command::new("kill")
        .args([sig, &pid.to_string()])
        .status()
        .expect("invoke POSIX kill");
    assert!(rc.success(), "kill {sig} {pid} failed");
}

#[cfg(unix)]
#[tokio::test]
async fn cli_relay_e2ee_forwarding_max_peers_and_graceful_sigterm() {
    let mut child = Command::new(flxctl_bin())
        .args([
            "relay",
            "--listen",
            "127.0.0.1:0",
            "--max-peers",
            "2",
            "--idle-timeout-secs",
            "15",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn flxctl relay");

    let stdout = child.stdout.take().expect("piped stdout");
    let mut reader = BufReader::new(stdout);
    let mut ready_line = String::new();
    reader
        .read_line(&mut ready_line)
        .expect("read ready JSON line");
    let ready: Value = serde_json::from_str(&ready_line).expect("parse ready JSON");

    assert_eq!(ready["ok"], true);
    assert_eq!(ready["code"], "OK");
    assert_eq!(ready["step_id"], "relay.listen");
    assert_eq!(ready["facts"]["engine"], "mesh_relay_server");
    assert_eq!(ready["facts"]["max_peers"], 2);
    assert_eq!(ready["facts"]["idle_timeout_secs"], 15);
    assert_eq!(ready["facts"]["zero_disk_persistence"], true);
    assert_eq!(ready["facts"]["plaintext_token_stored"], false);
    assert_eq!(ready["facts"]["zero_plaintext_forwarding"], true);

    let addr: SocketAddr = ready["facts"]["listen_addr"]
        .as_str()
        .expect("listen_addr")
        .parse()
        .expect("valid SocketAddr");

    // Connect two real E2EE peers and verify keepalive + bidirectional encrypted forwarding.
    let key_alice = [0x11u8; 32];
    let key_bob = [0x22u8; 32];
    let key_charlie = [0x33u8; 32];
    let shared_e2ee_key = [0x9Au8; 32];

    let mut alice = DerpRelayClient::connect(addr, key_alice, 1, Duration::from_secs(2))
        .await
        .expect("alice connect");
    let mut bob = DerpRelayClient::connect(addr, key_bob, 1, Duration::from_secs(2))
        .await
        .expect("bob connect");
    assert_eq!(alice.state(), DerpClientState::Ready);
    assert_eq!(bob.state(), DerpClientState::Ready);

    let rtt = alice
        .keepalive(Duration::from_secs(2))
        .await
        .expect("keepalive roundtrip");
    assert!(rtt < Duration::from_secs(1));

    let msg_a2b = b"wave27b-encrypted-relay-payload-alpha";
    alice
        .send_encrypted(key_bob, &shared_e2ee_key, msg_a2b)
        .await
        .expect("alice send_encrypted");
    let (src_a, plain_a) = bob
        .recv_encrypted(&shared_e2ee_key, Duration::from_secs(2))
        .await
        .expect("bob recv_encrypted");
    assert_eq!(src_a, key_alice);
    assert_eq!(plain_a, msg_a2b);

    let msg_b2a = b"wave27b-encrypted-relay-reply-beta";
    bob.send_encrypted(key_alice, &shared_e2ee_key, msg_b2a)
        .await
        .expect("bob send_encrypted");
    let (src_b, plain_b) = alice
        .recv_encrypted(&shared_e2ee_key, Duration::from_secs(2))
        .await
        .expect("alice recv_encrypted");
    assert_eq!(src_b, key_bob);
    assert_eq!(plain_b, msg_b2a);

    // 3rd peer MUST be rejected because `--max-peers 2` is active.
    let third = DerpRelayClient::connect(addr, key_charlie, 1, Duration::from_secs(2)).await;
    assert!(
        third.is_err(),
        "3rd peer MUST be rejected when --max-peers 2 is reached"
    );

    // Trigger SIGTERM while peers remain connected; MUST exit cleanly within 500ms.
    let stop_started = Instant::now();
    send_signal(child.id(), "-TERM");
    let status = child.wait().expect("wait relay exit");
    let elapsed = stop_started.elapsed();
    assert!(status.success(), "expected exit 0 on SIGTERM, got {status}");
    assert!(
        elapsed < Duration::from_millis(500),
        "SIGTERM graceful shutdown exceeded 500ms budget: {elapsed:?}"
    );
}

#[cfg(unix)]
#[test]
fn cli_relay_graceful_sigint_and_invalid_flag_negative_controls() {
    // 1. SIGINT graceful shutdown < 500ms
    let mut child = Command::new(flxctl_bin())
        .args(["relay", "--listen", "127.0.0.1:0", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn flxctl relay");
    let stdout = child.stdout.take().expect("piped stdout");
    let mut reader = BufReader::new(stdout);
    let mut ready_line = String::new();
    reader.read_line(&mut ready_line).expect("read ready JSON");
    let ready: Value = serde_json::from_str(&ready_line).expect("parse ready JSON");
    assert_eq!(ready["ok"], true);
    assert_eq!(ready["code"], "OK");

    let stop_started = Instant::now();
    send_signal(child.id(), "-INT");
    let status = child.wait().expect("wait relay exit");
    let elapsed = stop_started.elapsed();
    assert!(status.success(), "expected exit 0 on SIGINT, got {status}");
    assert!(
        elapsed < Duration::from_millis(500),
        "SIGINT graceful shutdown exceeded 500ms budget: {elapsed:?}"
    );

    // 2. Negative controls: --max-peers 0 and --idle-timeout-secs 0
    for bad_args in [
        vec![
            "relay",
            "--listen",
            "127.0.0.1:0",
            "--max-peers",
            "0",
            "--json",
        ],
        vec![
            "relay",
            "--listen",
            "127.0.0.1:0",
            "--idle-timeout-secs",
            "0",
            "--json",
        ],
        vec!["relay", "--listen", "not-a-socket-addr", "--json"],
    ] {
        let out = Command::new(flxctl_bin())
            .args(&bad_args)
            .output()
            .expect("run invalid flxctl relay");
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for {bad_args:?}"
        );
        let env: Value = serde_json::from_slice(&out.stdout).expect("parse error JSON");
        assert_eq!(env["ok"], false);
        assert_eq!(env["code"], "INVALID_ARGUMENT");
    }
}
