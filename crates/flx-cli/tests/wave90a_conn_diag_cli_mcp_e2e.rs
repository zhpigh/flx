//! Wave 90A zero-mock CLI & MCP symmetry E2E for `flxctl conn timeline|diagnose|quick-rule`
//! and MCP tools `flx_conn_timeline` / `flx_conn_diagnose` against a live `0600` UDS daemon.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{OutboundNode, OutboundProtocol, Profile, RoutingMode};
use flx_daemon::{ConnFlowMeta, ConnOpenSpec, DaemonConfig, start_daemon};
use serde_json::{Value, json};

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w90a-cli-{tag}-{}-{}",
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
async fn wave90a_conn_timeline_diagnose_quick_rule_cli_and_mcp_e2e() {
    let dir = unique_tmp_dir("parity");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let prof_path = dir.join("profile.json");
    let prof = Profile {
        mode: RoutingMode::Rule,
        selected_outbound: "hk-slow".to_string(),
        nodes: vec![
            OutboundNode {
                name: "hk-slow".to_string(),
                protocol: OutboundProtocol::Vless,
                server: "203.0.113.10".to_string(),
                port: 443,
                credential_ref: Some("ref".to_string()),
                group: None,
                transport_options: BTreeMap::new(),
                last_rtt_ms: None,
            },
            OutboundNode {
                name: "jp-fast".to_string(),
                protocol: OutboundProtocol::Hysteria2,
                server: "203.0.113.11".to_string(),
                port: 443,
                credential_ref: Some("ref".to_string()),
                group: None,
                transport_options: BTreeMap::new(),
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
    {
        let mut lat = h.runtime.latency_cache.write().await;
        lat.insert("hk-slow".into(), 650);
        lat.insert("jp-fast".into(), 31);
    }

    let g_slow = h
        .runtime
        .conn_tracker
        .try_register_with_meta(
            ConnOpenSpec {
                network: "tcp".into(),
                host: "slow.cli.example".into(),
                port: 443,
                rule_type: "FINAL".into(),
                rule_payload: String::new(),
                group: None,
                outbound: "hk-slow".into(),
                circle_id: None,
            },
            ConnFlowMeta {
                process_name: Some("curl".into()),
                app_name: Some("Terminal".into()),
                ttfb_ms: Some(680),
                ..ConnFlowMeta::default()
            },
        )
        .unwrap();
    let g_keep = h
        .runtime
        .conn_tracker
        .try_register_with_meta(
            ConnOpenSpec {
                network: "tcp".into(),
                host: "keep.cli.example".into(),
                port: 443,
                rule_type: "FINAL".into(),
                rule_payload: String::new(),
                group: None,
                outbound: "hk-slow".into(),
                circle_id: None,
            },
            ConnFlowMeta {
                process_name: Some("ssh".into()),
                app_name: Some("Terminal".into()),
                ttfb_ms: Some(40),
                ..ConnFlowMeta::default()
            },
        )
        .unwrap();

    // 1. CLI: flxctl conn timeline & diagnose
    let (ok, tl) = run_flxctl(
        &sock,
        &tok,
        &["conn", "timeline", "--group-by", "app", "--filter", "all"],
    )
    .await;
    assert!(ok && tl["code"] == "OK", "{tl:?}");
    assert_eq!(tl["facts"]["counts"]["all"], 2);
    assert_eq!(tl["facts"]["counts"]["slow"], 1);
    assert_eq!(tl["facts"]["groups"][0]["key"], "Terminal");

    let (ok, diag) = run_flxctl(&sock, &tok, &["conn", "diagnose", "--id", g_slow.id()]).await;
    assert!(ok && diag["code"] == "OK", "{diag:?}");
    assert_eq!(diag["facts"]["verdict"], "slow_exit");
    assert_eq!(diag["facts"]["suggested_rule"]["outbound"], "jp-fast");

    // 2. MCP stdio subprocess: symmetric flx_conn_timeline & flx_conn_diagnose
    let sock_mcp = sock.clone();
    let tok_mcp = tok.clone();
    let slow_id = g_slow.id().to_string();
    let (m_tl, m_diag) = tokio::task::spawn_blocking(move || {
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
        let m_tl = rpc(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "flx_conn_timeline", "arguments": { "group_by": "domain", "filter": "slow" } }
        }));
        let m_diag = rpc(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "flx_conn_diagnose", "arguments": { "id": slow_id } }
        }));
        drop(stdin);
        let _ = child.wait();
        (m_tl, m_diag)
    })
    .await
    .expect("spawn_blocking mcp");

    assert_eq!(m_tl["result"]["structuredContent"]["code"], "OK");
    assert_eq!(m_tl["result"]["structuredContent"]["facts"]["total"], 1);
    assert_eq!(
        m_diag["result"]["structuredContent"]["facts"]["verdict"],
        "slow_exit"
    );

    // 3. CLI: flxctl conn quick-rule -> selective disconnect closes ONLY slow.cli.example!
    let (ok, qr) = run_flxctl(
        &sock,
        &tok,
        &[
            "conn",
            "quick-rule",
            "--match-kind",
            "domain",
            "--pattern",
            "slow.cli.example",
            "--action",
            "exit",
            "--outbound",
            "jp-fast",
        ],
    )
    .await;
    assert!(ok && qr["code"] == "OK", "{qr:?}");
    assert_eq!(qr["facts"]["applied"], true);
    assert_eq!(qr["facts"]["disconnected_count"], 1);
    assert!(g_slow.is_cancelled());
    assert!(!g_keep.is_cancelled());

    drop((g_slow, g_keep));
    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
