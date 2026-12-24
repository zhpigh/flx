//! Comprehensive integration tests for V1 Open Access:
//! - Local + Virtual-LAN Whitelisted HTTP MCP server (`/health`, `/mcp`)
//! - Loopback allow, whitelisted LAN circle CIDR allow, non-whitelisted IP `403 Forbidden`
//! - IPv4-mapped IPv6 bypass rejection (`::ffff:203.0.113.7` -> `403`)
//! - 62-capability catalog, per-capability ACL block, AI permission-ceiling guard, malformed JSON `400`
//! - Primary `flx` binary stdio & offline execution parity.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::process::Command;
use std::sync::Arc;

use flx_cli::mcp::{McpBackend, McpServerContext};
use flx_cli::mcp_http::{
    HttpMcpConfig, IpCidr, LanCircleWhitelist, handle_http_connection, start_mcp_http_server,
};
use flx_cli::mcp_policy::{GlobalPermMode, McpPolicy, TOOL_CATALOG_META};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn flx_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flx")
}

async fn send_raw_tcp_http(addr: SocketAddr, raw_req: &str) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).await.expect("connect HTTP MCP");
    stream.write_all(raw_req.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    parse_http_json_response(&resp)
}

async fn send_duplex_http_as_peer(
    peer_ip: IpAddr,
    cfg: &HttpMcpConfig,
    ctx: &McpServerContext,
    raw_req: &str,
) -> (u16, Value) {
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let srv_fut = handle_http_connection(server, peer_ip, cfg, ctx);
    let cli_fut = async {
        client.write_all(raw_req.as_bytes()).await.unwrap();
        client.flush().await.unwrap();
        let mut resp = Vec::new();
        client.read_to_end(&mut resp).await.unwrap();
        resp
    };
    let (srv_res, raw_resp) = tokio::join!(srv_fut, cli_fut);
    srv_res.unwrap();
    parse_http_json_response(&raw_resp)
}

fn parse_http_json_response(raw: &[u8]) -> (u16, Value) {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n").expect("valid HTTP response");
    let status_line = head.lines().next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .expect("HTTP status code");
    let json_body: Value = serde_json::from_str(body).expect("JSON body");
    (status, json_body)
}

fn build_post_mcp(body: &str) -> String {
    format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn http_mcp_loopback_allow_62_tools_acl_and_malformed_json_rejection() {
    let mut policy = McpPolicy::open_access_default();
    policy.overrides.insert("flx_nodes_list".to_string(), false);
    let ctx = Arc::new(McpServerContext {
        backend: McpBackend::embedded_default(5_000),
        policy,
        locale_override: Some("en".to_string()),
    });
    let cfg = HttpMcpConfig {
        bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        allow_loopback: true,
        lan_circles: vec![LanCircleWhitelist {
            circle_id: "work".to_string(),
            cidr: IpCidr::parse("100.64.10.0/24").unwrap(),
        }],
        extra_cidrs: Vec::new(),
    };
    let handle = start_mcp_http_server(cfg, ctx).await.unwrap();
    let addr = handle.local_addr();

    // 1. GET /health over real loopback TCP -> 200 OK with 62 tools
    let (st, health) =
        send_raw_tcp_http(addr, "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
    assert_eq!(st, 200);
    assert_eq!(health["ok"], true);
    assert_eq!(health["tools"], 62);
    assert_eq!(health["allowed_lan_circles"][0], "work");

    // 2. POST /mcp tools/list -> returns all 62 capabilities with V2-ready markers
    let list_req = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {}
    }))
    .unwrap();
    let (st, list_resp) = send_raw_tcp_http(addr, &build_post_mcp(&list_req)).await;
    assert_eq!(st, 200);
    let tools = list_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 62);
    let brain = tools
        .iter()
        .find(|t| t["name"] == "flx_brain_status")
        .unwrap();
    assert_eq!(brain["annotations"]["v2Ready"], true);

    // 3. POST /mcp tools/call enabled read tool (`flx_status`) -> 200 OK
    let st_req = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "flx_status", "arguments": {} }
    }))
    .unwrap();
    let (st, st_resp) = send_raw_tcp_http(addr, &build_post_mcp(&st_req)).await;
    assert_eq!(st, 200);
    assert_eq!(st_resp["result"]["isError"], false);
    assert_eq!(st_resp["result"]["structuredContent"]["code"], "OK");

    // 4. Disabled capability (default-off danger tool `flx_sub_remove` & explicitly disabled `flx_nodes_list`) -> UNAUTHORIZED
    for disabled_tool in ["flx_sub_remove", "flx_sysproxy_set", "flx_nodes_list"] {
        let req = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": disabled_tool, "arguments": {} }
        }))
        .unwrap();
        let (st, resp) = send_raw_tcp_http(addr, &build_post_mcp(&req)).await;
        assert_eq!(st, 200);
        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(resp["result"]["structuredContent"]["code"], "UNAUTHORIZED");
        assert_eq!(
            resp["result"]["structuredContent"]["facts"]["reason"],
            "capability_disabled_by_acl"
        );
    }

    // 5. Kernel guardrail: AI cannot self-elevate permission ceiling via flx_config_set
    let elevate_req = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "flx_config_set",
            "arguments": { "key": "open_access.global_perm", "value": "full_access" }
        }
    }))
    .unwrap();
    let (st, elev_resp) = send_raw_tcp_http(addr, &build_post_mcp(&elevate_req)).await;
    assert_eq!(st, 200);
    assert_eq!(elev_resp["result"]["isError"], true);
    assert_eq!(
        elev_resp["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );
    assert_eq!(
        elev_resp["result"]["structuredContent"]["facts"]["reason"],
        "ai_cannot_elevate_permission_ceiling"
    );

    // 6. Malformed JSON -> HTTP 400 Bad Request + JSON-RPC -32700 Parse error
    let (st, bad_json) = send_raw_tcp_http(addr, &build_post_mcp("{not valid json")).await;
    assert_eq!(st, 400);
    assert_eq!(bad_json["error"]["code"], -32700);

    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn http_mcp_virtual_lan_circle_whitelist_allows_member_and_rejects_unlisted_with_403() {
    let ctx = Arc::new(McpServerContext {
        backend: McpBackend::embedded_default(5_000),
        policy: McpPolicy {
            global_perm: GlobalPermMode::ReadOnly,
            enforce_default_acl: true,
            overrides: Default::default(),
            timeout_sec: 15,
        },
        locale_override: Some("en".to_string()),
    });
    let cfg = HttpMcpConfig {
        bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        allow_loopback: false,
        lan_circles: vec![LanCircleWhitelist {
            circle_id: "studio".to_string(),
            cidr: IpCidr::parse("100.64.10.0/24").unwrap(),
        }],
        extra_cidrs: Vec::new(),
    };

    // 1. Real TCP loopback connection when `allow_loopback == false` MUST get 403 Forbidden!
    let handle = start_mcp_http_server(cfg.clone(), Arc::clone(&ctx))
        .await
        .unwrap();
    let (st, denied_tcp) = send_raw_tcp_http(
        handle.local_addr(),
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Forwarded-For: 100.64.10.42\r\n\r\n",
    )
    .await;
    assert_eq!(st, 403);
    assert_eq!(denied_tcp["error"]["code"], -32003);
    handle.shutdown().await;

    let status_req = build_post_mcp(
        &serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": { "name": "flx_status", "arguments": {} }
        }))
        .unwrap(),
    );

    // 2. Verified peer IP inside whitelisted virtual LAN circle `studio` (100.64.10.42) -> 200 OK
    let (st, ok_lan) = send_duplex_http_as_peer(
        IpAddr::V4(Ipv4Addr::new(100, 64, 10, 42)),
        &cfg,
        &ctx,
        &status_req,
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(ok_lan["result"]["structuredContent"]["code"], "OK");

    // 3. ReadOnly global_perm blocks Write tools even from whitelisted LAN peer
    let write_req = build_post_mcp(
        &serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": { "name": "flx_mode_set", "arguments": { "mode": "global" } }
        }))
        .unwrap(),
    );
    let (st, ro_denied) = send_duplex_http_as_peer(
        IpAddr::V4(Ipv4Addr::new(100, 64, 10, 42)),
        &cfg,
        &ctx,
        &write_req,
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(
        ro_denied["result"]["structuredContent"]["code"],
        "UNAUTHORIZED"
    );

    // 4. Non-whitelisted peers (another circle, physical LAN, public IP, IPv4-mapped IPv6) -> 403 Forbidden
    for rejected_ip in [
        IpAddr::V4(Ipv4Addr::new(100, 64, 20, 5)),
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 99)),
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)),
        IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0xcb00, 0x7107)),
    ] {
        let (st, denied) = send_duplex_http_as_peer(rejected_ip, &cfg, &ctx, &status_req).await;
        assert_eq!(st, 403, "expected 403 for peer {rejected_ip}");
        assert_eq!(denied["error"]["code"], -32003);
    }
}

#[test]
fn flx_primary_binary_works_for_offline_status_and_catalog_has_62_tools() {
    assert_eq!(TOOL_CATALOG_META.len(), 62);
    let out = Command::new(flx_bin())
        .args(["status", "--offline", "--json", "--locale", "en"])
        .output()
        .expect("run flx binary");
    assert!(out.status.success());
    let env: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(env["ok"], true);
    assert_eq!(env["code"], "OK");
    assert_eq!(env["facts"]["mode"], "rule");
}
