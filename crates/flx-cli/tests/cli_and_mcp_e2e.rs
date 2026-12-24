use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::{Value, json};
use tokio::net::TcpListener;

fn flxctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flxctl")
}

#[test]
fn cli_offline_status_exit_codes_and_two_layer_envelope() {
    // 1. Offline status returns exit 0 with two-layer JSON envelope
    let out = Command::new(flxctl_bin())
        .args(["status", "--offline", "--json", "--locale", "en"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let env: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(env["ok"], true);
    assert_eq!(env["code"], "OK");
    assert_eq!(env["facts"]["mode"], "rule");
    assert_eq!(env["facts"]["theme"], "system");
    assert_eq!(env["facts"]["locale"], "system");
    assert_eq!(env["active_locale"], "en");

    // 2. Unreachable daemon socket returns exit code 3 + DAEMON_UNREACHABLE
    let unreachable = Command::new(flxctl_bin())
        .args([
            "--socket",
            "/tmp/flx-nonexistent-test-99999.sock",
            "status",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(unreachable.status.code(), Some(3));
    let u_env: Value = serde_json::from_slice(&unreachable.stdout).unwrap();
    assert_eq!(u_env["ok"], false);
    assert_eq!(u_env["code"], "DAEMON_UNREACHABLE");

    // 3. Invalid CLI argument returns exit code 2
    let bad = Command::new(flxctl_bin())
        .args(["unknown-subcommand"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));

    // 4. Offline protocols capability inventory returns OK with full Wave 2 P0 stack
    let protos = Command::new(flxctl_bin())
        .args(["protocols", "--offline", "--json", "--locale", "en"])
        .output()
        .unwrap();
    assert!(protos.status.success());
    let p_env: Value = serde_json::from_slice(&protos.stdout).unwrap();
    assert_eq!(p_env["code"], "OK");
    let p_arr = p_env["facts"]["protocols"].as_array().unwrap();
    assert!(p_arr.iter().any(|v| v == "shadowsocks_2022"));
    assert!(p_arr.iter().any(|v| v == "hysteria2"));
    assert!(p_arr.iter().any(|v| v == "tuic"));
    assert!(p_arr.iter().any(|v| v == "wireguard"));
    let p_stat = p_env["facts"]["protocol_status"].as_array().unwrap();
    assert!(
        p_stat
            .iter()
            .any(|v| v["name"] == "anytls" && v["dialable"] == true)
    );
    assert!(
        p_stat
            .iter()
            .any(|v| v["name"] == "masque" && v["dialable"] == false)
    );

    // 5. Daemon MUST fail fast with exit code 2 on non-loopback --mixed-listen
    let non_loopback = Command::new(flxctl_bin())
        .args(["daemon", "--mixed-listen", "0.0.0.0:7890"])
        .output()
        .unwrap();
    assert_eq!(non_loopback.status.code(), Some(2));
}

#[tokio::test]
async fn mcp_stdio_subprocess_full_9_tool_e2e() {
    // Start a real local TCP listener for flx_probe_target & flx_diagnose
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let target_addr = listener.local_addr().unwrap();
    let accept_task = tokio::spawn(async move {
        for _ in 0..3 {
            let _ = listener.accept().await;
        }
    });

    let mut child = Command::new(flxctl_bin())
        .args([
            "--socket",
            "/tmp/flx-mcp-standalone-no-daemon.sock",
            "--locale",
            "en",
            "mcp",
            "--confirm-ms",
            "5000",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let mut send_recv = |req: Value| -> Value {
        let line = serde_json::to_string(&req).unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        let mut resp_line = String::new();
        reader.read_line(&mut resp_line).unwrap();
        serde_json::from_str(&resp_line).unwrap()
    };

    // 1. initialize
    let init = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {}
    }));
    assert_eq!(init["result"]["serverInfo"]["name"], "flxctl-mcp");

    // 2. tools/list must expose all 62 V1 Open Access capabilities (flx-design.html L2363-2465)
    let list =
        send_recv(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 62);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for expected in concat!(
        "flx_status,flx_sub_list,flx_nodes_list,flx_diagnose_tcp,flx_diagnose,flx_mode_set,flx_nodes_select,",
        "flx_rules_temp_add,flx_isolated_proxy_create,flx_rollback,flx_heal,flx_mesh_status,flx_mesh_peers,",
        "flx_mesh_expose,flx_intent_connect,flx_liquid_status,flx_liquid_route,flx_feedback_preview,",
        "flx_feedback_submit,flx_feedback_crash_pending,flx_feedback_crash_dismiss,flx_feedback_friction,",
        "flx_l1_observability,flx_capture_waterfall,flx_capture_rewrite_list,flx_capture_replay,flx_capture_export_har,",
        "flx_rules_list,flx_rules_test,flx_rules_draft,flx_dns_geo_status,flx_dns_explain_split,flx_dns_stats,",
        "flx_route_evolve_status,flx_route_evolve_reset,flx_conn_timeline,flx_conn_diagnose"
    )
    .split(',')
    {
        assert!(names.contains(&expected), "missing MCP tool {expected}");
    }

    // 3. flx_status
    let st = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "flx_status", "arguments": {} }
    }));
    assert_eq!(st["result"]["structuredContent"]["code"], "OK");
    assert_eq!(st["result"]["structuredContent"]["facts"]["mode"], "rule");

    // 4. flx_probe_target against real local listener
    let probe = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "flx_probe_target",
            "arguments": { "host": "127.0.0.1", "port": target_addr.port() }
        }
    }));
    assert_eq!(probe["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        probe["result"]["structuredContent"]["facts"]["reachable"],
        true
    );

    // 5. flx_diagnose against real local listener
    let diag = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "flx_diagnose",
            "arguments": { "url": format!("http://{target_addr}/check") }
        }
    }));
    assert_eq!(diag["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        diag["result"]["structuredContent"]["facts"]["outcome"],
        "HEALTHY"
    );

    // 6. flx_add_temp_rule blocked by Anti-Self-Lockout pin
    let pinned = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
            "name": "flx_add_temp_rule",
            "arguments": {
                "match_type": "domain_exact",
                "value": "api.anthropic.com",
                "outbound": "reject",
                "ttl_secs": 30
            }
        }
    }));
    assert_eq!(
        pinned["result"]["structuredContent"]["code"],
        "PINNED_BY_ANTI_SELF_LOCKOUT"
    );

    // 7. flx_switch_mode enters 2PC APPROVAL_REQUIRED, then flx_rollback reverts
    let sw = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "flx_switch_mode",
            "arguments": { "mode": "global", "reason": "mcp test" }
        }
    }));
    assert_eq!(
        sw["result"]["structuredContent"]["code"],
        "APPROVAL_REQUIRED"
    );

    let rb = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": { "name": "flx_rollback", "arguments": { "reason": "revert" } }
    }));
    assert_eq!(
        rb["result"]["structuredContent"]["code"],
        "ROLLBACK_TRIGGERED"
    );
    assert_eq!(rb["result"]["structuredContent"]["facts"]["mode"], "rule");

    // 8. flx_create_isolated_proxy with null arguments MUST normalize & enforce actor=ai:mcp
    let px = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": {
            "name": "flx_create_isolated_proxy",
            "arguments": null
        }
    }));
    assert_eq!(px["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        px["result"]["structuredContent"]["facts"]["proxy"]["actor_id"],
        "ai:mcp"
    );
    assert!(
        px["result"]["structuredContent"]["facts"]["proxy"]["listen_addr"]
            .as_str()
            .unwrap()
            .starts_with("127.0.0.1:")
    );

    // 8b. Five-plane QoS/Trust fields on MCP tool & UntrustedExternal TTL taint guard (> 300s rejected)
    let tainted_px = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/call",
        "params": {
            "name": "flx_create_isolated_proxy",
            "arguments": {
                "outbound": "direct",
                "ttl_secs": 600,
                "client_plane": "ori",
                "qos_class": "realtime_av",
                "trust": "untrusted_external"
            }
        }
    }));
    assert_eq!(
        tainted_px["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );
    let ok_plane_rule = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 12,
        "method": "tools/call",
        "params": {
            "name": "flx_add_temp_rule",
            "arguments": {
                "match_type": "domain_suffix",
                "value": "media.ori.internal",
                "outbound": "direct",
                "ttl_secs": 120,
                "client_plane": "ori",
                "qos_class": "realtime_av",
                "trust": "untrusted_external"
            }
        }
    }));
    assert_eq!(ok_plane_rule["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        ok_plane_rule["result"]["structuredContent"]["facts"]["lease"]["client_plane"],
        "ori"
    );
    assert_eq!(
        ok_plane_rule["result"]["structuredContent"]["facts"]["lease"]["qos_class"],
        "realtime_av"
    );
    assert_eq!(
        ok_plane_rule["result"]["structuredContent"]["facts"]["lease"]["trust"],
        "untrusted_external"
    );

    // 9. flx_rollback with omitted arguments MUST still execute cleanly as ai:mcp
    let rb2 = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": { "name": "flx_rollback" }
    }));
    assert_eq!(
        rb2["result"]["structuredContent"]["code"],
        "ROLLBACK_TRIGGERED"
    );

    // Clean EOF shutdown
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
    accept_task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_daemon_backend_forwards_per_tool_locale_override() {
    let tmp = std::env::temp_dir().join(format!("flx-mcp-daemon-loc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let sock_path = tmp.join("flx.sock");
    let tok_path = tmp.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: tok_path.clone(),
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    let mut child = Command::new(flxctl_bin())
        .args([
            "--socket",
            sock_path.to_str().unwrap(),
            "--token-file",
            tok_path.to_str().unwrap(),
            "--locale",
            "en",
            "mcp",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "flx_status",
            "arguments": { "locale": "zh-Hans" }
        }
    });
    writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
    stdin.flush().unwrap();

    let mut resp_line = String::new();
    reader.read_line(&mut resp_line).unwrap();
    let resp: Value = serde_json::from_str(&resp_line).unwrap();
    assert_eq!(resp["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        resp["result"]["structuredContent"]["active_locale"],
        "zh-Hans"
    );

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&tmp);
}
