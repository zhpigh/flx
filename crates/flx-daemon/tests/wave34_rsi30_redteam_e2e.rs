//! Wave 34 RSI #30 Red-Team Zero-Mock Negative Controls:
//! 1. UDS parent-dir & atomic `bind -> chmod 0600 -> lstat -> rename` guards.
//! 2. UDS Slowloris timeout, oversized frame cap, max concurrency cap, and <500ms clean shutdown.
//! 3. Parameter upfront `s.trim() == s && !s.is_empty()` & strict whitelist across RPC handlers.
//! 4. SSRF NAT64 (`64:ff9b::/96` & `64:ff9b:1::/48`) + IPv4-compat + trailing-dot loopback blocks.

use std::fs;
use std::net::{IpAddr, Ipv6Addr};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flx_core::dns::{DnsAnomalyKind, DnsHealthWatchdog};
use flx_core::host::{is_ipv4_compat_v6, is_loopback_hostname, is_nat64_v6};
use flx_daemon::feedback_relay::post_anonymous_relay;
use flx_daemon::{
    DaemonClient, DaemonConfig, UdsServerLimits, fetch_bytes_hardened,
    resolve_subscription_ips_with_resolver, start_daemon, start_daemon_with_limits,
};
use flx_i18n::ResponseCode;
use flx_proto::BootstrapResolver;
use flx_proto::transport::is_safe_bootstrap_ip;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("flx-r30-{label}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}

#[cfg(unix)]
#[tokio::test]
async fn rsi30_defense1_uds_parent_dir_and_atomic_bind_negative_controls() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let root = unique_temp_dir("uds-neg");

    // 1. Symlink parent directory must be refused.
    let real_parent = root.join("real");
    fs::create_dir_all(&real_parent).unwrap();
    fs::set_permissions(&real_parent, fs::Permissions::from_mode(0o700)).unwrap();
    let sym_parent = root.join("sym-parent");
    symlink(&real_parent, &sym_parent).unwrap();
    let err = start_daemon(DaemonConfig {
        socket_path: sym_parent.join("flx.sock"),
        token_file: root.join("t1.token"),
        profile_path: None,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(60),
        mixed_listen_addr: None,
    })
    .await
    .expect_err("symlink parent dir must be rejected");
    assert!(matches!(
        err,
        flx_daemon::DaemonError::Io(ref io) if io.kind() == std::io::ErrorKind::PermissionDenied
    ));

    // 2. Group-writable (0775) & world-writable (0777) parent directories must be refused.
    for (name, mode) in [("gw", 0o775), ("ww", 0o777), ("sticky", 0o1700)] {
        let bad_dir = root.join(name);
        fs::create_dir_all(&bad_dir).unwrap();
        fs::set_permissions(&bad_dir, fs::Permissions::from_mode(mode)).unwrap();
        let err = start_daemon(DaemonConfig {
            socket_path: bad_dir.join("flx.sock"),
            token_file: root.join(format!("{name}.token")),
            profile_path: None,
            confirm_window: Duration::from_secs(2),
            token_ttl: Duration::from_secs(60),
            mixed_listen_addr: None,
        })
        .await
        .expect_err("unsafe parent dir permissions must be rejected");
        assert!(
            matches!(
                err,
                flx_daemon::DaemonError::Io(ref io) if io.kind() == std::io::ErrorKind::PermissionDenied
            ),
            "mode {mode:#o} must return PermissionDenied"
        );
    }

    // 3. Pre-planted symlink at socket_path must be refused without touching target.
    let safe_dir = root.join("safe");
    fs::create_dir_all(&safe_dir).unwrap();
    fs::set_permissions(&safe_dir, fs::Permissions::from_mode(0o700)).unwrap();
    let victim = root.join("victim.txt");
    fs::write(&victim, b"intact").unwrap();
    let sym_sock = safe_dir.join("flx.sock");
    symlink(&victim, &sym_sock).unwrap();
    let err = start_daemon(DaemonConfig {
        socket_path: sym_sock,
        token_file: safe_dir.join("flx.token"),
        profile_path: None,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(60),
        mixed_listen_addr: None,
    })
    .await
    .expect_err("symlink socket_path must be rejected");
    assert!(matches!(
        err,
        flx_daemon::DaemonError::Io(ref io) if io.kind() == std::io::ErrorKind::PermissionDenied
    ));
    assert_eq!(fs::read(&victim).unwrap(), b"intact");

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn rsi30_defense2_slowloris_oversized_concurrency_and_fast_shutdown() {
    let dir = unique_temp_dir("slowloris");
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");

    let handle = start_daemon_with_limits(
        DaemonConfig {
            socket_path: sock.clone(),
            token_file: tok_file.clone(),
            profile_path: None,
            confirm_window: Duration::from_secs(2),
            token_ttl: Duration::from_secs(60),
            mixed_listen_addr: None,
        },
        UdsServerLimits {
            read_timeout: Duration::from_millis(200),
            write_timeout: Duration::from_millis(200),
            max_frame_bytes: 512,
            max_connections: 2,
        },
    )
    .await
    .expect("start_daemon_with_limits");

    // 1. Slowloris partial frame without `\n` must be terminated by server read_timeout.
    let mut slow = UnixStream::connect(&sock).await.unwrap();
    slow.write_all(br#"{"jsonrpc":"2.0","id":1"#).await.unwrap();
    let mut buf = [0u8; 64];
    let n = tokio::time::timeout(Duration::from_millis(1200), slow.read(&mut buf))
        .await
        .expect("Slowloris client must see server close within timeout")
        .unwrap();
    assert_eq!(n, 0, "expected EOF when Slowloris connection times out");

    // 2. Oversized newline-less frame (>512 B) must return INVALID_ARGUMENT and close.
    let mut big = UnixStream::connect(&sock).await.unwrap();
    let mut payload = vec![b'x'; 1024];
    payload.push(b'\n');
    big.write_all(&payload).await.unwrap();
    let mut line = String::new();
    let mut br = BufReader::new(big);
    let read_n = tokio::time::timeout(Duration::from_secs(2), br.read_line(&mut line))
        .await
        .expect("oversized frame response")
        .unwrap();
    assert!(read_n > 0);
    let parsed: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(parsed["result"]["code"], "INVALID_ARGUMENT");

    // 3. Concurrency cap (max_connections=2): 3rd simultaneous connection is smoothly rejected.
    let mut hold1 = UnixStream::connect(&sock).await.unwrap();
    let mut hold2 = UnixStream::connect(&sock).await.unwrap();
    hold1.write_all(b"{").await.unwrap();
    hold2.write_all(b"{").await.unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;

    let mut third = UnixStream::connect(&sock).await.unwrap();
    let _ = third
        .write_all(
            format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"status\",\"params\":{{}},\"token\":\"{}\"}}\n",
                handle.token
            )
            .as_bytes(),
        )
        .await;
    let mut rbuf = [0u8; 64];
    let third_res = tokio::time::timeout(Duration::from_millis(500), third.read(&mut rbuf))
        .await
        .expect("3rd connection must not hang");
    assert!(
        matches!(third_res, Ok(0) | Err(_)),
        "expected saturated 3rd connection to close/reset, got {third_res:?}"
    );

    drop(hold1);
    drop(hold2);
    tokio::time::sleep(Duration::from_millis(40)).await;
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".into()));
    assert_eq!(
        client.call("status", json!({})).await.code,
        ResponseCode::Ok
    );

    // 4. Shutdown with active Slowloris connections must finish in <500ms without deadlock.
    let mut stuck1 = UnixStream::connect(&sock).await.unwrap();
    let mut stuck2 = UnixStream::connect(&sock).await.unwrap();
    stuck1.write_all(b"{\"partial\":").await.unwrap();
    stuck2.write_all(b"{\"partial\":").await.unwrap();
    let t_down = Instant::now();
    handle.shutdown().await;
    let down_ms = t_down.elapsed().as_millis();
    assert!(
        down_ms < 500,
        "shutdown took {down_ms}ms (>=500ms) with active Slowloris clients"
    );
    assert!(!sock.exists() && !tok_file.exists());
    drop((stuck1, stuck2));
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rsi30_defense3_param_trim_and_strict_whitelist_negative_controls() {
    let dir = unique_temp_dir("trim");
    let handle = start_daemon(DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(300),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), Some("en".into()));

    let bad_calls: &[(&str, Value)] = &[
        ("intent.connect", json!({ "target": "   " })),
        ("intent.connect", json!({ "target": " example.com " })),
        ("heal.run", json!({ "target": " 127.0.0.1:80 " })),
        ("liquid.route", json!({ "target": " github.com " })),
        ("diagnose", json!({ "url": " https://example.com " })),
        ("node.select", json!({ "outbound": "   " })),
        ("node.select", json!({ "outbound": " direct " })),
        ("nodes.remove", json!({ "name": "  hk-01  " })),
        (
            "lease.add",
            json!({
                "expr": { "type": "domain_suffix", "value": "example.com" },
                "outbound": " direct "
            }),
        ),
        ("isolated_proxy.create", json!({ "outbound": " direct " })),
        (
            "pair.request",
            json!({ "code": "FLX-AAAA-BBBB", "peer_pubkey_hex": " aabb ", "device_name": "mac" }),
        ),
        (
            "pair.request",
            json!({ "code": "FLX-AAAA-BBBB", "peer_pubkey_hex": "aabb", "device_name": "   " }),
        ),
        (
            "pair.request",
            json!({ "code": "FLX-AAAA-BBBB", "peer_pubkey_hex": "aabb", "device_name": " mac " }),
        ),
        (
            "mesh.expose",
            json!({ "port": 17322, "allowed_peers": [" flx://peer/aaaa "] }),
        ),
        (
            "mesh.expose",
            json!({ "port": 17322, "allowed_peers": ["   "] }),
        ),
        (
            "circle.create",
            json!({ "circle_id": " work ", "display_name": "Work" }),
        ),
        (
            "circle.set_vpn_share",
            json!({ "circle_id": "personal", "mode": " exit_only ", "target_group_id": "g1" }),
        ),
        (
            "group.upsert",
            json!({ "group_id": " g1 ", "name": "G1", "node_ids": ["hk-01"] }),
        ),
        (
            "group.upsert",
            json!({ "group_id": "g1", "name": "G1", "node_ids": [" hk-01 "] }),
        ),
        (
            "route.active_exits",
            json!({ "query": { "app_process": "   " } }),
        ),
        (
            "route.active_exits",
            json!({ "query": { "src_peer": " peer-1 " } }),
        ),
        (
            "rules.test",
            json!({ "target": "example.com", "node_name": " hk-01 " }),
        ),
    ];

    for (method, params) in bad_calls {
        let env = client.call(method, params.clone()).await;
        assert_eq!(
            env.code,
            ResponseCode::InvalidArgument,
            "{method} with {params} must fail with INVALID_ARGUMENT, got {:?}",
            env.code
        );
    }

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rsi30_defense4_ssrf_nat64_and_trailing_dot_loopback_negative_controls() {
    let nat64_loopback: Ipv6Addr = "64:ff9b::127.0.0.1".parse().unwrap();
    let nat64_private: Ipv6Addr = "64:ff9b::10.0.0.1".parse().unwrap();
    let nat64_local_use: Ipv6Addr = "64:ff9b:1::10.0.0.1".parse().unwrap();
    let nat64_local_loopback: Ipv6Addr = "64:ff9b:1::127.0.0.1".parse().unwrap();
    let ipv4_compat: Ipv6Addr = "::127.0.0.1".parse().unwrap();

    for ip in [
        nat64_loopback,
        nat64_private,
        nat64_local_use,
        nat64_local_loopback,
    ] {
        assert!(is_nat64_v6(ip), "{ip} must match is_nat64_v6");
        assert!(!is_safe_bootstrap_ip(IpAddr::V6(ip)));
    }
    assert!(is_ipv4_compat_v6(ipv4_compat));
    assert!(!is_safe_bootstrap_ip(IpAddr::V6(ipv4_compat)));
    assert!(is_loopback_hostname("localhost."));
    assert!(is_loopback_hostname("sub.localhost."));

    let wd = DnsHealthWatchdog::default();
    assert_eq!(
        wd.inspect_answer(IpAddr::V6(nat64_loopback), true),
        Some(DnsAnomalyKind::PoisonedAnswer)
    );
    assert_eq!(
        wd.inspect_answer(IpAddr::V6(nat64_local_use), true),
        Some(DnsAnomalyKind::PoisonedAnswer)
    );

    let resolver = BootstrapResolver::global();
    // Direct resolver checks (including trailing dot and NAT64 even when allow_loopback=true)
    for (host, allow_lo) in [
        ("localhost.", false),
        ("api.localhost.", false),
        ("127.0.0.1.", false),
        ("64:ff9b::127.0.0.1", false),
        ("64:ff9b::127.0.0.1", true),
        ("64:ff9b:1::10.0.0.1", false),
        ("64:ff9b:1::10.0.0.1", true),
    ] {
        let err = resolve_subscription_ips_with_resolver(host, 80, allow_lo, &resolver)
            .await
            .expect_err("SSRF host must be blocked");
        assert_eq!(
            err.code,
            ResponseCode::InvalidArgument,
            "expected InvalidArgument for host={host} allow_lo={allow_lo}"
        );
    }

    for url in [
        "http://[64:ff9b::127.0.0.1]/",
        "http://[64:ff9b:1::10.0.0.1]/",
        "http://[64:ff9b:1::127.0.0.1]/",
        "http://localhost./",
        "http://sub.localhost./",
        "http://127.0.0.1./",
        "http://[::1.]/",
    ] {
        let err = fetch_bytes_hardened(url, 4096, 3, false, &resolver)
            .await
            .expect_err("fetch_bytes_hardened must reject SSRF URL");
        assert_eq!(err.code, ResponseCode::InvalidArgument, "url={url}");
    }

    for relay_url in [
        "http://[64:ff9b::127.0.0.1]/v1/submit",
        "http://[64:ff9b:1::10.0.0.1]/v1/submit",
        "http://localhost./v1/submit",
    ] {
        let err = post_anonymous_relay(relay_url, "{}", false)
            .await
            .expect_err("post_anonymous_relay must reject NAT64/localhost.");
        assert_eq!(err.code, ResponseCode::InvalidArgument, "relay={relay_url}");
    }
}
