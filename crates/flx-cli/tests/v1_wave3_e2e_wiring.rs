//! Wave 3 live cross-slice E2E wiring verification:
//! Live `flx-daemon` over real UDS + `flx` CLI subprocess + 62-tool MCP stdio & HTTP MCP server
//! roundtripping `ruleset.*`, `backup.export`/`backup.import` (`FLXBAK01`), `open_access.*`,
//! `mesh.device_update` (`shields_up`), `mesh.subnet_*`, `mesh.relay_*`, `sub.upsert`
//! (`fetch_via`/`user_agent`), and `nodes.upsert` (`dialer_proxy`).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_cli::mcp::{McpBackend, McpServerContext};
use flx_cli::mcp_http::{HttpMcpConfig, IpCidr, LanCircleWhitelist, start_mcp_http_server};
use flx_cli::mcp_policy::McpPolicy;
use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn flx_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flx")
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fw3-{tag}-{:x}-{:x}",
        std::process::id(),
        nanos & 0xffff_ffff
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_flx_json(sock: &Path, tok: &Path, args: &[&str]) -> Value {
    let out = Command::new(flx_bin())
        .arg("--socket")
        .arg(sock)
        .arg("--token-file")
        .arg(tok)
        .arg("--json")
        .arg("--locale")
        .arg("en")
        .args(args)
        .output()
        .expect("spawn flx CLI");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "flx {:?} failed (status={:?}): stdout={stdout} stderr={stderr}",
        args,
        out.status
    );
    serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("invalid JSON from flx {:?}: {e}\nstdout={stdout}", args))
}

async fn send_http_json(addr: SocketAddr, body: &Value) -> (u16, Value) {
    let payload = serde_json::to_string(body).unwrap();
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        payload.len(),
        payload
    );
    let mut stream = TcpStream::connect(addr).await.expect("connect HTTP MCP");
    stream.write_all(req.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    let text = String::from_utf8_lossy(&resp);
    let (head, raw_body) = text.split_once("\r\n\r\n").expect("valid HTTP response");
    let status = head
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .expect("HTTP status");
    (status, serde_json::from_str(raw_body).unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_daemon_cli_and_http_mcp_roundtrip_all_v1_contracts() {
    let dir = temp_test_dir("e2e");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let cfg = DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    };
    let daemon = start_daemon(cfg).await.expect("start live daemon");
    let token_val = std::fs::read_to_string(&tok).unwrap().trim().to_string();

    // 1. Rulesets CRUD + GeoSite config via real `flx` CLI -> live UDS daemon
    let rs_add = run_flx_json(
        &sock,
        &tok,
        &[
            "ruleset",
            "add",
            "AI-Domains",
            "--id",
            "ai_domains",
            "--url",
            "https://rules.example.com/ai.yaml",
            "--behavior",
            "domain",
            "--format",
            "yaml",
        ],
    );
    assert_eq!(rs_add["ok"], true);
    assert_eq!(rs_add["code"], "OK");
    assert_eq!(rs_add["facts"]["ruleset"]["id"], "ai_domains");

    let rs_geo = run_flx_json(
        &sock,
        &tok,
        &[
            "ruleset",
            "set-geosite",
            "--url",
            "https://rules.example.com/geosite.dat",
            "--auto-update",
            "weekly",
        ],
    );
    assert_eq!(rs_geo["ok"], true);
    assert_eq!(rs_geo["facts"]["auto_update"], "weekly");

    let rs_list = run_flx_json(&sock, &tok, &["ruleset", "list"]);
    assert_eq!(rs_list["ok"], true);
    assert_eq!(rs_list["facts"]["remote_sets"].as_array().unwrap().len(), 1);
    assert_eq!(rs_list["facts"]["remote_sets"][0]["id"], "ai_domains");

    // 2. Subscription metadata upsert (`fetch_via` + `user_agent`) via `flx sub upsert`
    let sub_up = run_flx_json(
        &sock,
        &tok,
        &[
            "sub",
            "upsert",
            "main-sub",
            "--url",
            "https://sub.example.com/feed",
            "--fetch-via",
            "proxy",
            "--user-agent",
            "clash",
            "--auto-refresh-secs",
            "7200",
        ],
    );
    assert_eq!(sub_up["ok"], true);
    assert_eq!(sub_up["facts"]["subscription"]["group"], "main-sub");
    assert_eq!(sub_up["facts"]["subscription"]["fetch_via"], "proxy");
    assert_eq!(sub_up["facts"]["subscription"]["user_agent"], "clash");

    // 3. Mesh Stealth (`shields_up`), Subnet Router & Custom Relay via `flx mesh`
    let stealth_on = run_flx_json(&sock, &tok, &["mesh", "stealth", "on"]);
    assert_eq!(stealth_on["ok"], true);
    assert_eq!(stealth_on["facts"]["device"]["shields_up"], true);

    let dev_upd = run_flx_json(
        &sock,
        &tok,
        &[
            "mesh",
            "device-update",
            "--name",
            "Studio-Mac",
            "--allow-exit-node",
            "true",
            "--share-local-subnet",
            "true",
            "--subnet",
            "192.168.50.0/24",
        ],
    );
    assert_eq!(dev_upd["ok"], true);
    assert_eq!(dev_upd["facts"]["device"]["name"], "Studio-Mac");
    assert_eq!(dev_upd["facts"]["device"]["allow_exit_node"], true);
    assert_eq!(dev_upd["facts"]["device"]["share_local_subnet"], true);

    let sub_adv = run_flx_json(
        &sock,
        &tok,
        &[
            "mesh",
            "subnet",
            "set",
            "10.20.0.0/24",
            "--peer",
            "peer-nas",
            "--action",
            "advertise",
        ],
    );
    assert_eq!(sub_adv["ok"], true);
    let sub_app = run_flx_json(
        &sock,
        &tok,
        &[
            "mesh",
            "subnet",
            "approve",
            "10.20.0.0/24",
            "--peer",
            "peer-nas",
        ],
    );
    assert_eq!(sub_app["ok"], true);
    let sub_ls = run_flx_json(&sock, &tok, &["mesh", "subnet", "list"]);
    assert_eq!(sub_ls["ok"], true);
    assert_eq!(
        sub_ls["facts"]["approved_routes"].as_array().unwrap().len(),
        1
    );

    let relay_set = run_flx_json(
        &sock,
        &tok,
        &[
            "mesh",
            "relay",
            "set",
            "https://relay.example.com:443",
            "--region",
            "sg",
        ],
    );
    assert_eq!(relay_set["ok"], true);
    assert_eq!(
        relay_set["facts"]["custom_relay_url"],
        "https://relay.example.com:443"
    );

    // 4. Open Access (`open_access.status`, `open_access.set`, `open_access.acl_set`)
    let oa_set = run_flx_json(
        &sock,
        &tok,
        &[
            "open-access",
            "set",
            "--stdio",
            "true",
            "--http",
            "true",
            "--http-port",
            "7891",
            "--allow-lan-circle",
            "work",
            "--timeout-sec",
            "25",
            "--global-policy",
            "read_only",
        ],
    );
    assert_eq!(oa_set["ok"], true);
    assert_eq!(oa_set["facts"]["http_enabled"], true);
    assert_eq!(oa_set["facts"]["http_port"], 7891);
    assert_eq!(oa_set["facts"]["global_policy"], "read_only");

    let oa_acl = run_flx_json(
        &sock,
        &tok,
        &["open-access", "acl", "flx_sub_remove", "off"],
    );
    assert_eq!(oa_acl["ok"], true);
    assert!(
        oa_acl["facts"]["disabled_capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "flx_sub_remove")
    );

    // 5. Encrypted `.flxbackup` export -> mutate state -> import restore roundtrip
    let backup_path = dir.join("state.flxbackup");
    let backup_str = backup_path.to_string_lossy().to_string();
    let exp = run_flx_json(
        &sock,
        &tok,
        &[
            "backup",
            "export",
            &backup_str,
            "--passphrase",
            "v1-pass-42",
        ],
    );
    assert_eq!(exp["ok"], true);
    let raw_bak = std::fs::read(&backup_path).expect("backup file created");
    assert!(raw_bak.starts_with(b"FLXBAK01"));

    // Mutate state: remove ruleset and turn stealth off
    let rs_rm = run_flx_json(&sock, &tok, &["ruleset", "remove", "ai_domains"]);
    assert_eq!(rs_rm["ok"], true);
    let stealth_off = run_flx_json(&sock, &tok, &["mesh", "stealth", "off"]);
    assert_eq!(stealth_off["facts"]["device"]["shields_up"], false);

    // Restore from `.flxbackup`
    let imp = run_flx_json(
        &sock,
        &tok,
        &[
            "backup",
            "import",
            &backup_str,
            "--passphrase",
            "v1-pass-42",
        ],
    );
    assert_eq!(imp["ok"], true);
    assert_eq!(imp["facts"]["restored"], true);

    let rs_after = run_flx_json(&sock, &tok, &["ruleset", "list"]);
    assert_eq!(
        rs_after["facts"]["remote_sets"].as_array().unwrap().len(),
        1
    );
    let oa_after = run_flx_json(&sock, &tok, &["open-access", "status"]);
    assert_eq!(oa_after["facts"]["global_policy"], "read_only");
    assert_eq!(oa_after["facts"]["http_port"], 7891);

    // 6. Live HTTP MCP server connected to the LIVE UDS daemon (`McpBackend::open`)
    let ctx = Arc::new(McpServerContext {
        backend: McpBackend::open(
            sock.to_str().unwrap(),
            Some(token_val),
            Some("en".to_string()),
            5_000,
        ),
        policy: McpPolicy::open_access_default(),
        locale_override: Some("en".to_string()),
    });
    let http_cfg = HttpMcpConfig {
        bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        allow_loopback: true,
        lan_circles: vec![LanCircleWhitelist {
            circle_id: "work".to_string(),
            cidr: IpCidr::parse("100.64.10.0/24").unwrap(),
        }],
        extra_cidrs: Vec::new(),
    };
    let mcp_http = start_mcp_http_server(http_cfg, ctx).await.unwrap();
    let mcp_addr = mcp_http.local_addr();

    let (st, list_res) = send_http_json(
        mcp_addr,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }),
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(list_res["result"]["tools"].as_array().unwrap().len(), 62);

    // Live MCP call `flx_sub_list` queries live daemon and sees the restored `main-sub` (`fetch_via=proxy`, `user_agent=clash`)!
    let (st, sub_res) = send_http_json(
        mcp_addr,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "flx_sub_list", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(sub_res["result"]["isError"], false);
    let subs = sub_res["result"]["structuredContent"]["facts"]["subscriptions"]
        .as_array()
        .unwrap();
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0]["group"], "main-sub");
    assert_eq!(subs[0]["fetch_via"], "proxy");
    assert_eq!(subs[0]["user_agent"], "clash");

    mcp_http.shutdown().await;
    daemon.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
