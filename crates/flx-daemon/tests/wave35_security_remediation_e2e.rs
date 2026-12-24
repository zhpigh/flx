//! Wave 35 zero-mock security & regression E2E tests for `flx-daemon`:
//! - P0-1: Per-user `0700` default runtime path policy + `/tmp/flx.sock` refusal.
//! - P0-2: IPv6 6to4/Teredo/SIIT/Discard/Doc/Benchmark/ORCHID & Zone-ID SSRF defenses.
//! - P1-1: Atomic `0700` parent creation, `token_file` parent audit, deep-path collision-free
//!   short temp socket, and exit `(dev, ino)` guard.
//! - P1-4: Redacted `Debug` on `DaemonClient`/`LinkCoreClient` + `read_capability_token_0600`
//!   symlink, FIFO (non-blocking), special mode bits, and >4096B OOM rejections.
//! - P2-1: Unauthenticated `Unauthorized` & >4 consecutive blank lines immediate close.
//! - P2-2: IPv6 loopback `Host: [::1]:<port>` header in `post_anonymous_relay`.

use std::fs;
use std::net::{IpAddr, Ipv6Addr};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flx_daemon::feedback_relay::{canonicalize_relay_endpoint, post_anonymous_relay};
use flx_daemon::link_core::{LinkCoreClient, LinkDiscoveryError, read_capability_token_0600};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonError, default_runtime_dir_from, default_socket_path,
    fetch_bytes_hardened, resolve_subscription_ips_with_resolver, start_daemon,
};
use flx_i18n::ResponseCode;
use flx_proto::BootstrapResolver;
use flx_proto::transport::is_safe_bootstrap_ip;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, UnixStream};

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let short: String = label.chars().take(4).collect();
    let dir = std::env::temp_dir().join(format!(
        "f35-{short}-{:x}-{:x}",
        std::process::id(),
        nanos & 0xffff_ffff
    ));
    fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}

#[tokio::test]
async fn p0_1_default_runtime_dir_policy_and_tmp_socket_refused() {
    assert_eq!(
        default_runtime_dir_from(Some("/run/user/501"), Some("/Users/alice"), Some("alice")),
        PathBuf::from("/run/user/501/flx")
    );
    #[cfg(target_os = "macos")]
    {
        assert_eq!(
            default_runtime_dir_from(None, Some("/Users/alice"), Some("alice")),
            PathBuf::from("/Users/alice/Library/Application Support/flx")
        );
        // Oversized HOME (> 95 bytes with Application Support/flx/flx.sock) falls back cleanly.
        let long_home = "/Users/".to_string() + &"a".repeat(60);
        let fallback = default_runtime_dir_from(None, Some(&long_home), Some("alice"));
        assert!(fallback.join("flx.sock").as_os_str().len() < 96);
    }
    #[cfg(not(target_os = "macos"))]
    assert_eq!(
        default_runtime_dir_from(None, Some("/Users/alice"), Some("alice")),
        PathBuf::from("/Users/alice/.flx/run")
    );
    let no_home = default_runtime_dir_from(None, None, Some("alice"));
    assert_ne!(no_home, PathBuf::from("/tmp"));
    assert!(no_home.join("flx.sock").as_os_str().len() < 96);

    let cfg = DaemonConfig::default();
    assert_ne!(cfg.socket_path, PathBuf::from("/tmp/flx.sock"));
    assert_ne!(cfg.token_file, PathBuf::from("/tmp/flx.token"));
    assert_eq!(cfg.socket_path, default_socket_path());
    assert!(cfg.socket_path.as_os_str().len() < 96);

    // `/tmp/flx.sock` MUST remain refused fail-closed on Unix.
    #[cfg(unix)]
    {
        let dir = unique_temp_dir("tmp-refuse");
        let err = start_daemon(DaemonConfig {
            socket_path: PathBuf::from("/tmp/flx.sock"),
            token_file: dir.join("flx.token"),
            profile_path: None,
            confirm_window: Duration::from_secs(2),
            token_ttl: Duration::from_secs(60),
            mixed_listen_addr: None,
        })
        .await
        .expect_err("/tmp/flx.sock must be refused");
        assert!(matches!(
            err,
            DaemonError::Io(ref io) if io.kind() == std::io::ErrorKind::PermissionDenied
        ));
        let _ = fs::remove_dir_all(&dir);
    }
}

#[tokio::test]
async fn p0_2_ipv6_transition_and_zone_id_ssrf_negative_controls() {
    let blocked_v6 = [
        "2002:7f00:0001::1",
        "2002:a9fe:a9fe::1",
        "2001:0000:4136:e378:8000:63bf:3fff:fdd2",
        "::ffff:0:127.0.0.1",
        "::ffff:0:10.0.0.1",
        "100::1",
        "2001:2::1",
        "2001:db8::1",
        "2001:10::1",
        "2001:20::1",
    ];
    let resolver = BootstrapResolver::global();
    for raw in blocked_v6 {
        let ip: Ipv6Addr = raw.parse().unwrap();
        assert!(
            !is_safe_bootstrap_ip(IpAddr::V6(ip)),
            "bootstrap must block {raw}"
        );
        let err = resolve_subscription_ips_with_resolver(raw, 80, true, &resolver)
            .await
            .expect_err("subscription resolver must block non-global IPv6");
        assert_eq!(err.code, ResponseCode::InvalidArgument, "host={raw}");
        let url = format!("http://[{raw}]/sub");
        let ferr = fetch_bytes_hardened(&url, 4096, 2, false, &resolver)
            .await
            .expect_err("fetch_bytes_hardened must block non-global IPv6");
        assert_eq!(ferr.code, ResponseCode::InvalidArgument, "url={url}");
    }

    for zone_url in [
        "http://[fe80::1%eth0]/sub",
        "http://[::1%25lo0]/sub",
        "http://[not-valid-v6]/sub",
    ] {
        let ferr = fetch_bytes_hardened(zone_url, 4096, 2, true, &resolver)
            .await
            .expect_err("fetch_bytes_hardened must reject IPv6 Zone-ID");
        assert_eq!(ferr.code, ResponseCode::InvalidArgument, "url={zone_url}");
        assert!(canonicalize_relay_endpoint(zone_url).is_err());
    }
    assert!(is_safe_bootstrap_ip(IpAddr::V6(
        "2606:4700:4700::1111".parse().unwrap()
    )));
}

#[cfg(unix)]
#[tokio::test]
async fn p1_1_atomic_dir_token_parent_audit_and_exit_inode_guard() {
    use std::os::unix::fs::PermissionsExt;

    let root = unique_temp_dir("p1-1");

    // 1. Unsafe token_file parent directory (0777) MUST be refused.
    let safe_sock_dir = root.join("sock");
    let bad_tok_dir = root.join("bad-tok");
    fs::create_dir_all(&bad_tok_dir).unwrap();
    fs::set_permissions(&bad_tok_dir, fs::Permissions::from_mode(0o777)).unwrap();
    let err = start_daemon(DaemonConfig {
        socket_path: safe_sock_dir.join("flx.sock"),
        token_file: bad_tok_dir.join("flx.token"),
        profile_path: None,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(60),
        mixed_listen_addr: None,
    })
    .await
    .expect_err("world-writable token_file parent dir must be rejected");
    assert!(matches!(
        err,
        DaemonError::Io(ref io) if io.kind() == std::io::ErrorKind::PermissionDenied
    ));

    // 2. Non-existent nested parent dir created atomically with 0700.
    let nested = root.join("nested").join("run");
    let sock = nested.join("flx.sock");
    let tok = nested.join("flx.token");
    let handle_a = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: None,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(60),
        mixed_listen_addr: None,
    })
    .await
    .expect("daemon A start");
    assert_eq!(
        fs::metadata(&nested).unwrap().permissions().mode() & 0o777,
        0o700
    );

    // 3. Exit inode guard: daemon B replaces socket/token; daemon A shutdown MUST NOT delete B's files.
    let handle_b = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: None,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(60),
        mixed_listen_addr: None,
    })
    .await
    .expect("daemon B atomic replace");

    let token_b = handle_b.token.clone();
    handle_a.shutdown().await;
    assert!(sock.exists(), "daemon A must not unlink daemon B's socket");
    assert!(tok.exists(), "daemon A must not unlink daemon B's token");
    let client_b = DaemonClient::new(&sock, token_b, Some("en".into()));
    assert_eq!(
        client_b.call("status", json!({})).await.code,
        ResponseCode::Ok
    );

    handle_b.shutdown().await;
    assert!(!sock.exists() && !tok.exists());
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[tokio::test]
async fn p1_4_redacted_debug_and_hardened_token_file_reader() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let secret = "flx_super_secret_cap_token_987654321";
    let dc = DaemonClient::new("/tmp/dummy.sock", secret.to_string(), None);
    let lc = LinkCoreClient::new("/tmp/dummy.sock", secret.to_string(), None);
    let dc_dbg = format!("{dc:?}");
    let lc_dbg = format!("{lc:?}");
    assert!(dc_dbg.contains("[REDACTED]") && !dc_dbg.contains(secret));
    assert!(lc_dbg.contains("[REDACTED]") && !lc_dbg.contains(secret));

    let dir = unique_temp_dir("p1-4-tok");

    // 1. Symlink rejected
    let real_tok = dir.join("real.token");
    fs::write(&real_tok, "valid-tok").unwrap();
    fs::set_permissions(&real_tok, fs::Permissions::from_mode(0o600)).unwrap();
    let sym_tok = dir.join("sym.token");
    symlink(&real_tok, &sym_tok).unwrap();
    assert!(matches!(
        read_capability_token_0600(&sym_tok),
        Err(LinkDiscoveryError::TokenFileRead { ref source, .. })
            if source.kind() == std::io::ErrorKind::PermissionDenied
    ));

    // 2. 0600 FIFO rejected immediately without hanging
    let fifo = dir.join("fifo.token");
    let mk = std::process::Command::new("mkfifo")
        .arg("-m")
        .arg("0600")
        .arg(&fifo)
        .status()
        .expect("mkfifo available on unix");
    assert!(mk.success());
    let t0 = Instant::now();
    let fifo_res = read_capability_token_0600(&fifo);
    assert!(
        t0.elapsed() < Duration::from_millis(500),
        "FIFO read must fail immediately without blocking"
    );
    assert!(matches!(
        fifo_res,
        Err(LinkDiscoveryError::TokenFileRead { ref source, .. })
            if source.kind() == std::io::ErrorKind::PermissionDenied
    ));

    // 3. Special mode bits (sticky 01600) rejected
    let sticky_tok = dir.join("sticky.token");
    fs::write(&sticky_tok, "valid-tok").unwrap();
    fs::set_permissions(&sticky_tok, fs::Permissions::from_mode(0o1600)).unwrap();
    assert!(matches!(
        read_capability_token_0600(&sticky_tok),
        Err(LinkDiscoveryError::UnsafeTokenPermissions(_, 0o1600))
    ));

    // 4. Oversized token file (>4096 bytes) rejected
    let huge_tok = dir.join("huge.token");
    fs::write(&huge_tok, "A".repeat(8192)).unwrap();
    fs::set_permissions(&huge_tok, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(matches!(
        read_capability_token_0600(&huge_tok),
        Err(LinkDiscoveryError::TokenFileRead { ref source, .. })
            if source.kind() == std::io::ErrorKind::InvalidData
    ));

    // Positive control: 0600 regular file succeeds
    assert_eq!(read_capability_token_0600(&real_tok).unwrap(), "valid-tok");
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p2_1_and_p2_2_unauth_close_blank_limit_and_ipv6_host_header() {
    let dir = unique_temp_dir("p2");
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: None,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(60),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    // P2-1a: Unauthenticated connection closes immediately after first Unauthorized response.
    let mut s1 = UnixStream::connect(&sock).await.unwrap();
    s1.write_all(br#"{"jsonrpc":"2.0","id":1,"method":"status","params":{},"token":"wrong"}"#)
        .await
        .unwrap();
    s1.write_all(b"\n").await.unwrap();
    let mut br1 = BufReader::new(s1);
    let mut first = String::new();
    let n1 = tokio::time::timeout(Duration::from_secs(1), br1.read_line(&mut first))
        .await
        .unwrap()
        .unwrap();
    assert!(n1 > 0);
    let parsed: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(parsed["result"]["code"], "UNAUTHORIZED");
    let mut second = String::new();
    let n2 = tokio::time::timeout(Duration::from_millis(500), br1.read_line(&mut second))
        .await
        .expect("server must close unauthenticated connection after Unauthorized")
        .unwrap();
    assert_eq!(n2, 0, "expected EOF after first Unauthorized");

    // P2-1b: Consecutive blank lines (>4) close connection immediately.
    let mut s2 = UnixStream::connect(&sock).await.unwrap();
    s2.write_all(b"\n\n\n\n\n").await.unwrap();
    let mut buf = [0u8; 32];
    let n_blank = tokio::time::timeout(Duration::from_millis(500), s2.read(&mut buf))
        .await
        .expect("server must close connection after >4 blank lines")
        .unwrap();
    assert_eq!(n_blank, 0);

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);

    // P2-2: IPv6 loopback relay sends properly bracketed `Host: [::1]:<port>` header.
    if let Ok(listener) = TcpListener::bind("[::1]:0").await {
        let port = listener.local_addr().unwrap().port();
        let captured = std::sync::Arc::new(tokio::sync::Mutex::new(String::new()));
        let cap_bg = std::sync::Arc::clone(&captured);
        let srv = tokio::spawn(async move {
            if let Ok((mut conn, _)) = listener.accept().await {
                let mut req_buf = vec![0u8; 4096];
                if let Ok(n) = conn.read(&mut req_buf).await {
                    *cap_bg.lock().await = String::from_utf8_lossy(&req_buf[..n]).into_owned();
                }
                let body = r#"{"id":"v6_ok"}"#;
                let resp = format!(
                    "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = conn.write_all(resp.as_bytes()).await;
            }
        });
        let url = format!("http://[::1]:{port}/v1/submit");
        let out = post_anonymous_relay(&url, r#"{"schema":"sovereign.feedback.v1"}"#, true)
            .await
            .expect("IPv6 loopback relay submit must succeed");
        assert_eq!(out.http_status, 201);
        let _ = srv.await;
        let raw_req = captured.lock().await.clone();
        let expected_host = format!("Host: [::1]:{port}\r\n");
        assert!(
            raw_req.contains(&expected_host),
            "expected '{expected_host}' in request:\n{raw_req}"
        );
    }
}
