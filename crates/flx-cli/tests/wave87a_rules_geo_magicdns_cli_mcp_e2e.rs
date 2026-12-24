//! Wave 87A CLI & MCP human-AI parity E2E for `flxctl rules ...`, `flxctl dns ...`,
//! and the 6 read-only/safe MCP tools (`flx_rules_list`, `flx_rules_test`, `flx_rules_draft`,
//! `flx_geo_status`, `flx_dns_explain_split`, `flx_dns_cache_stats`).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::{DaemonConfig, start_daemon};
use serde_json::{Value, json};

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w87a-cli-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_flxctl(sock: &Path, tok: &Path, args: &[&str]) -> (bool, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_flxctl"))
        .arg("--json")
        .arg("--socket")
        .arg(sock)
        .arg("--token-file")
        .arg(tok)
        .args(args)
        .output()
        .expect("run flxctl");
    let v: Value = serde_json::from_slice(&out.stdout).expect("valid JSON envelope");
    (out.status.success(), v)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wave87a_rules_geo_magicdns_cli_and_mcp_human_ai_parity_e2e() {
    let dir = unique_tmp_dir("parity");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let h = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    // Seed two isolated circles (`personal` & `work`) for `.flx` MagicDNS checks.
    let (personal_fqdn, personal_ip, work_fqdn) = {
        let owner = Actor::Human("owner".into());
        let mut c = h.runtime.wave31.circles.write().await;
        c.create_circle("work", "work", &owner).unwrap();
        let p = c.add_peer("personal", "p-mac", "mac", &owner).unwrap();
        let w = c.add_peer("work", "w-db", "db", &owner).unwrap();
        (p.fqdn, p.virtual_ip.to_string(), w.fqdn)
    };

    // 1. CLI parity: `rules list|test|draft|geo-status` and `dns stats|explain|resolve`.
    let (ok, list_cli) = run_flxctl(&sock, &tok, &["rules", "list"]);
    assert!(ok && list_cli["code"] == "OK");

    let (ok, test_cli) = run_flxctl(
        &sock,
        &tok,
        &["rules", "test", "https://www.baidu.com/s?wd=NOLEAK_CLI"],
    );
    assert!(ok && test_cli["code"] == "OK");
    assert_eq!(test_cli["facts"]["dns_split_route"], "cn_direct_dns");
    assert!(!test_cli.to_string().contains("NOLEAK_CLI"));

    let (ok, draft_cli) = run_flxctl(&sock, &tok, &["rules", "draft", "claude.ai 走 direct"]);
    assert!(ok && draft_cli["code"] == "OK");
    assert_eq!(draft_cli["facts"]["preview_only"], true);
    assert_eq!(draft_cli["facts"]["draft"]["outbound"], "direct");

    let (ok, geo_cli) = run_flxctl(
        &sock,
        &tok,
        &[
            "rules",
            "geo-status",
            "--domain",
            "www.baidu.com",
            "--ip",
            "114.114.114.114",
        ],
    );
    assert!(ok && geo_cli["code"] == "OK");
    assert_eq!(geo_cli["facts"]["matched_domain_tag"], "CN");
    assert_eq!(geo_cli["facts"]["matched_ip_tag"], "CN");

    let (ok, dns_ok) = run_flxctl(
        &sock,
        &tok,
        &["dns", "resolve", &personal_fqdn, "--circle", "personal"],
    );
    assert!(ok && dns_ok["code"] == "OK");
    assert_eq!(dns_ok["facts"]["resolution"]["ip"], personal_ip);

    let (ok_cross, dns_cross) = run_flxctl(
        &sock,
        &tok,
        &["dns", "resolve", &work_fqdn, "--circle", "personal"],
    );
    assert!(!ok_cross && dns_cross["code"] == "NOT_FOUND");

    let (ok, exp_cli) = run_flxctl(
        &sock,
        &tok,
        &["dns", "explain", &work_fqdn, "--circle", "personal"],
    );
    assert!(ok && exp_cli["code"] == "OK");
    assert_eq!(exp_cli["facts"]["magic_dns_allowed"], false);
    assert_eq!(exp_cli["facts"]["reason"], "cross_circle_magic_dns_denied");

    // 2. MCP stdio parity across all 6 new read-only/safe tools.
    let mut child = Command::new(env!("CARGO_BIN_EXE_flxctl"))
        .arg("--socket")
        .arg(&sock)
        .arg("--token-file")
        .arg(&tok)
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

    let m_list = rpc(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "flx_rules_list", "arguments": {} }
    }));
    assert_eq!(m_list["result"]["structuredContent"]["code"], "OK");

    let m_test = rpc(json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": { "name": "flx_rules_test", "arguments": { "target": "https://www.baidu.com/" } }
    }));
    assert_eq!(
        m_test["result"]["structuredContent"]["facts"]["dns_split_route"],
        "cn_direct_dns"
    );

    let m_draft = rpc(json!({
        "jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": { "name": "flx_rules_draft", "arguments": { "prompt": "claude.ai 走 direct" } }
    }));
    assert_eq!(m_draft["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        m_draft["result"]["structuredContent"]["facts"]["draft"]["outbound"],
        "direct"
    );

    let m_geo = rpc(json!({
        "jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": { "name": "flx_geo_status", "arguments": { "query_domain": "www.baidu.com", "query_ip": "114.114.114.114" } }
    }));
    assert_eq!(
        m_geo["result"]["structuredContent"]["facts"]["matched_domain_tag"],
        geo_cli["facts"]["matched_domain_tag"]
    );

    let m_exp = rpc(json!({
        "jsonrpc": "2.0", "id": 6, "method": "tools/call",
        "params": { "name": "flx_dns_explain_split", "arguments": { "domain": work_fqdn, "circle_id": "personal" } }
    }));
    assert_eq!(
        m_exp["result"]["structuredContent"]["facts"]["magic_dns_allowed"],
        false
    );
    assert_eq!(
        m_exp["result"]["structuredContent"]["facts"]["reason"],
        "cross_circle_magic_dns_denied"
    );

    let m_stats = rpc(json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": { "name": "flx_dns_cache_stats", "arguments": {} }
    }));
    assert_eq!(m_stats["result"]["structuredContent"]["code"], "OK");
    assert_eq!(
        m_stats["result"]["structuredContent"]["facts"]["magic_dns_circles"],
        json!(["personal", "work"])
    );

    drop(stdin);
    let _ = child.wait();
    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
