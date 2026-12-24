//! Wave 89B CLI & MCP human-AI parity E2E for `flxctl route evolve-status|evolve-reset|evolve-observe`
//! and MCP tools `flx_route_evolve_status` / `flx_route_evolve_reset` against a live `0600` UDS daemon.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{OutboundNode, OutboundProtocol, Profile, RoutingMode};
use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::{Value, json};

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w89b-cli-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn run_flxctl(sock: &Path, tok: &Path, args: &[&str]) -> (bool, Value) {
    let sock = sock.to_path_buf();
    let tok = tok.to_path_buf();
    let owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    tokio::task::spawn_blocking(move || {
        let out = Command::new(env!("CARGO_BIN_EXE_flxctl"))
            .arg("--json")
            .arg("--socket")
            .arg(&sock)
            .arg("--token-file")
            .arg(&tok)
            .args(&owned)
            .output()
            .expect("run flxctl");
        let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON envelope");
        (out.status.success(), v)
    })
    .await
    .expect("spawn_blocking flxctl")
}

#[tokio::test]
async fn wave89b_auto_evolve_cli_and_mcp_parity_e2e() {
    let dir = unique_tmp_dir("parity");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let prof_path = dir.join("profile.json");
    let prof = Profile {
        mode: RoutingMode::Rule,
        selected_outbound: "jp-reality".to_string(),
        nodes: vec![
            OutboundNode {
                name: "hk-quic".to_string(),
                protocol: OutboundProtocol::Hysteria2,
                server: "203.0.113.10".to_string(),
                port: 443,
                credential_ref: Some("ref".to_string()),
                group: None,
                transport_options: BTreeMap::new(),
                last_rtt_ms: None,
            },
            OutboundNode {
                name: "jp-reality".to_string(),
                protocol: OutboundProtocol::Vless,
                server: "203.0.113.11".to_string(),
                port: 443,
                credential_ref: Some("ref".to_string()),
                group: None,
                transport_options: BTreeMap::from([("security".into(), "reality".into())]),
                last_rtt_ms: None,
            },
        ],
        ..Profile::default()
    };
    prof.save_to_file(&prof_path).unwrap();

    let h = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(prof_path),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    // 1. CLI: observe real sample -> query evolve-status -> verify distilled preference.
    let (ok, obs) = run_flxctl(
        &sock,
        &tok,
        &[
            "route",
            "evolve-observe",
            "github.com",
            "--exit",
            "hk-quic",
            "--ttfb-ms",
            "29",
            "--loss-bps",
            "0",
        ],
    )
    .await;
    assert!(ok && obs["code"] == "OK");
    assert_eq!(obs["facts"]["observation"]["best_exit"], "hk-quic");
    assert_eq!(
        obs["facts"]["observation"]["ladder_tier"],
        "quic_high_throughput"
    );

    let (ok, st_cli) = run_flxctl(&sock, &tok, &["route", "evolve-status", "--limit", "10"]).await;
    assert!(ok && st_cli["code"] == "OK");
    assert_eq!(st_cli["facts"]["entry_count"], 1);
    assert_eq!(st_cli["facts"]["preferences"][0]["target"], "github.com");
    assert_eq!(st_cli["facts"]["preferences"][0]["best_exit"], "hk-quic");

    // 2. MCP stdio subprocess: symmetric status & reset calls.
    let sock_mcp = sock.clone();
    let tok_mcp = tok.clone();
    let (m_status, m_reset) = tokio::task::spawn_blocking(move || {
        let mut child = Command::new(env!("CARGO_BIN_EXE_flxctl"))
            .arg("--socket")
            .arg(&sock_mcp)
            .arg("--token-file")
            .arg(&tok_mcp)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn flxctl mcp");
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut rpc = |req: Value| -> Value {
            writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
            stdin.flush().unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            serde_json::from_str(line.trim()).expect("valid MCP JSON")
        };
        let _ = rpc(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
        let m_status = rpc(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "flx_route_evolve_status", "arguments": { "target": "github.com" } }
        }));
        let m_reset = rpc(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "flx_route_evolve_reset", "arguments": { "target": "github.com" } }
        }));
        drop(stdin);
        let _ = child.wait();
        (m_status, m_reset)
    })
    .await
    .expect("spawn_blocking mcp");

    assert_eq!(m_status["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        m_status["result"]["structuredContent"]["facts"]["entry_count"],
        1
    );
    assert_eq!(
        m_status["result"]["structuredContent"]["facts"]["resolved"]["outbound"],
        "hk-quic"
    );
    assert_eq!(m_reset["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        m_reset["result"]["structuredContent"]["facts"]["cleared_count"],
        1
    );
    assert_eq!(
        m_reset["result"]["structuredContent"]["facts"]["remaining_count"],
        0
    );

    // 3. CLI confirms reset cleared all entries and CLI evolve-reset is idempotent.
    let (ok, st_after) = run_flxctl(&sock, &tok, &["route", "evolve-status"]).await;
    assert!(ok && st_after["code"] == "OK");
    assert_eq!(st_after["facts"]["entry_count"], 0);

    let (ok, rst_cli) = run_flxctl(&sock, &tok, &["route", "evolve-reset"]).await;
    assert!(ok && rst_cli["code"] == "OK");
    assert_eq!(rst_cli["facts"]["cleared_count"], 0);

    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
