//! Wave 58 P0/P1 zero-mock positive & negative control regression suite:
//! 1. Real AnyTLS TLS+mux client wired through `ControlPlane::diagnose` and `isolated_proxy.create`
//!    (never returns `"Stage 2 descriptor and not yet dialable"`).
//! 2. Permanent non-dialable invariants: non-dialable protocols are strictly excluded from
//!    `healthy_count`, `select_default_outbound`, `select_safe_fallback_outbound`, `auto:fastest`,
//!    and `nodes.test_latency` recommendations.
//! 3. Negative control: profile front-loaded with `any_tls` nodes against a restricted
//!    `DialerRegistry` lacking `anytls` proves `healthy_count` excludes them and default selection
//!    skips them to fall back to the first dialable node (`vless`/`trojan`/`shadowsocks`).
//! 4. Exhaustive 31-variant parity between `OutboundProtocol::is_dialable()`,
//!    `default_dialer_registry()`, and `protocols.list` / `protocol_capabilities()`.

use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flx_core::{
    Actor, AdaptiveNodeScorer, DialerRegistry, OutboundNode, OutboundProtocol, Profile,
    build_region_member_groups, filter_routable_proxy_nodes, select_default_outbound,
    select_default_outbound_with_registry, select_safe_fallback_outbound,
    summarize_subscription_health_with_registry_at,
};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::{
    AnyTlsServer, ShadowsocksDialer, TrojanDialer, VlessDialer, default_dialer_registry,
    protocol_capabilities, sha256_cert_fingerprint_hex,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() % 1_000_000_000)
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("flx-w58-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}

fn make_node(name: &str, proto: OutboundProtocol, server: &str, port: u16) -> OutboundNode {
    OutboundNode::new(
        name,
        proto,
        server,
        port,
        Some("pw".into()),
        BTreeMap::new(),
    )
}

async fn start_test_daemon(dir: &Path, profile_path: Option<PathBuf>) -> DaemonHandle {
    start_daemon(DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(60),
        mixed_listen_addr: None,
    })
    .await
    .unwrap()
}

async fn spawn_echo_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                while let Ok(n) = sock.read(&mut buf).await {
                    if n == 0 || sock.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (addr, task)
}

#[tokio::test]
async fn p0_anytls_diagnose_and_isolated_proxy_use_real_tls_handshake() {
    let (echo_addr, echo_task) = spawn_echo_server().await;
    let cert = rcgen::generate_simple_self_signed(vec!["anytls.local".to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let key_der = cert.signing_key.serialize_der();
    let pin = sha256_cert_fingerprint_hex(&cert_der);

    let srv = AnyTlsServer::bind_with_upstream_override(
        "127.0.0.1:0".parse().unwrap(),
        "w58-anytls-secret",
        cert_der,
        key_der,
        Vec::new(),
        Some(echo_addr),
    )
    .await
    .unwrap();

    let dir = unique_dir("anytls-real");
    let profile_path = dir.join("profile.json");
    let mut opts = BTreeMap::new();
    opts.insert("sni".into(), "anytls.local".into());
    opts.insert("fingerprint".into(), pin);
    let anytls_node = OutboundNode::new(
        "JP-AnyTLS-01",
        OutboundProtocol::AnyTls,
        "127.0.0.1",
        srv.listen_addr.port(),
        Some("w58-anytls-secret".into()),
        opts,
    );
    let mut profile = Profile {
        mode: flx_core::RoutingMode::Global,
        selected_outbound: "JP-AnyTLS-01".to_string(),
        ..Profile::default()
    };
    profile.nodes.push(anytls_node);
    profile.save_to_file(&profile_path).unwrap();

    let handle = start_test_daemon(&dir, Some(profile_path)).await;
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), Some("en".into()));

    // 1. Live `diagnose` RPC executes real AnyTLS TLS+mux handshake (never "not yet dialable").
    let diag = client
        .call(
            "diagnose",
            json!({ "url": "https://example.com:443", "timeout_ms": 3000 }),
        )
        .await;
    assert_eq!(diag.code, ResponseCode::Ok);
    assert_eq!(diag.facts["selected_outbound"], "JP-AnyTLS-01");
    assert_eq!(diag.facts["outbound_protocol"], "any_tls");
    assert_eq!(diag.facts["probe_ok"], true, "diagnose={}", diag.facts);
    assert_eq!(diag.facts["outcome"], "HEALTHY");
    assert!(diag.facts["diagnostic"].is_null());
    assert!(srv.stats.auth_ok.load(Ordering::Acquire) >= 1);

    // 2. Live `isolated_proxy.create` bound to AnyTLS tunnels real bytes through AnyTlsServer.
    let iso = client
        .call(
            "isolated_proxy.create",
            json!({
                "outbound": "JP-AnyTLS-01",
                "ttl_secs": 30,
                "actor_kind": "human",
                "actor_id": "owner",
                "reason": "w58 anytls proxy check"
            }),
        )
        .await;
    assert_eq!(iso.code, ResponseCode::Ok);
    let listen = iso.facts["proxy"]["listen_addr"].as_str().unwrap();
    let mut stream = TcpStream::connect(listen).await.unwrap();
    stream
        .write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
        .await
        .unwrap();
    let mut hdr = [0u8; 128];
    let n = stream.read(&mut hdr).await.unwrap();
    assert!(String::from_utf8_lossy(&hdr[..n]).contains("200"));
    stream.write_all(b"wave58-anytls-ping").await.unwrap();
    let mut reply = [0u8; 64];
    let rn = stream.read(&mut reply).await.unwrap();
    assert_eq!(&reply[..rn], b"wave58-anytls-ping");
    assert!(srv.stats.streams_opened.load(Ordering::Acquire) >= 2);

    handle.shutdown().await;
    srv.shutdown().await;
    echo_task.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p0_non_dialable_protocols_excluded_from_health_default_and_latency() {
    use OutboundProtocol as P;
    let (echo_addr, echo_task) = spawn_echo_server().await;
    let dir = unique_dir("non-dialable");
    let handle = start_test_daemon(&dir, None).await;
    let nodes = vec![
        make_node("US-Masque-01", P::Masque, "127.0.0.1", echo_addr.port()),
        make_node("JP-Snell-01", P::Snell, "198.51.100.2", 443),
        make_node("DE-OpenVPN-01", P::OpenVpn, "198.51.100.3", 1194),
        make_node("SG-Mieru-01", P::Mieru, "198.51.100.4", 443),
        make_node("UK-Tailscale-01", P::Tailscale, "198.51.100.5", 41641),
        make_node("HK-VLESS-01", P::Vless, "198.51.100.10", 443),
        make_node("TW-Trojan-01", P::Trojan, "198.51.100.11", 443),
        make_node("KR-SS-01", P::Shadowsocks, "198.51.100.12", 8388),
        make_node("JP-AnyTLS-01", P::AnyTls, "198.51.100.13", 443),
    ];

    assert_eq!(select_default_outbound(&nodes), "HK-VLESS-01");
    assert_eq!(select_safe_fallback_outbound(&nodes), "HK-VLESS-01");
    let routable = filter_routable_proxy_nodes(&nodes);
    assert_eq!(routable.len(), 4);
    assert!(routable.iter().all(|n| n.protocol.is_dialable()));
    let groups = build_region_member_groups(&nodes);
    assert_eq!(groups["auto:fastest"].len(), 4);
    assert!(!groups["auto:fastest"].contains(&"US-Masque-01".to_string()));

    let only_non_dialable = nodes[..5].to_vec();
    assert_eq!(select_default_outbound(&only_non_dialable), "direct");
    let scorer = AdaptiveNodeScorer::new();
    assert_eq!(
        scorer
            .summarize_subscription_health(&only_non_dialable)
            .healthy_count,
        0
    );

    let human = Actor::Human("owner".into());
    handle
        .control_plane
        .import_nodes(&human, nodes, "seed mixed")
        .await;
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), Some("en".into()));

    for method in ["status", "heal.status", "sub.list"] {
        let env = client.call(method, json!({})).await;
        assert_eq!(env.code, ResponseCode::Ok);
        assert_eq!(env.facts["healthy_count"], 4, "method={method}");
    }

    let lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["US-Masque-01"], "timeout_ms": 500 }),
        )
        .await;
    assert_eq!(lat.code, ResponseCode::Ok);
    let results = lat.facts["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["reachable"], false);
    assert!(lat.facts["recommended_outbound"].is_null());

    handle.shutdown().await;
    echo_task.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p0_negative_control_undialable_anytls_excluded_from_health_and_default_selection() {
    use OutboundProtocol as P;
    let mut nodes: Vec<OutboundNode> = (1..=10)
        .map(|i| make_node(&format!("AnyTLS-{i:02}"), P::AnyTls, "198.51.100.20", 443))
        .collect();
    nodes.push(make_node("VLESS-Fallback", P::Vless, "198.51.100.30", 443));
    nodes.push(make_node(
        "Trojan-Fallback",
        P::Trojan,
        "198.51.100.31",
        443,
    ));
    nodes.push(make_node(
        "SS-Fallback",
        P::Shadowsocks,
        "198.51.100.32",
        8388,
    ));

    let mut restricted = DialerRegistry::with_core_defaults();
    restricted.register(Arc::new(VlessDialer));
    restricted.register(Arc::new(TrojanDialer));
    restricted.register(Arc::new(ShadowsocksDialer));
    assert!(!restricted.is_protocol_dialable("anytls"));

    let scorer = AdaptiveNodeScorer::new();
    let health = summarize_subscription_health_with_registry_at(
        &scorer,
        &nodes,
        &restricted,
        Instant::now(),
    );
    assert_eq!(health.healthy_count, 3);
    assert_eq!(
        select_default_outbound_with_registry(&nodes, &restricted),
        "VLESS-Fallback"
    );
}

#[tokio::test]
async fn p0_protocols_list_and_enum_dialable_parity_is_honest() {
    use OutboundProtocol::*;
    let all_variants = [
        Direct,
        Reject,
        Socks5,
        HttpConnect,
        Vless,
        Hysteria2,
        Tuic,
        Shadowsocks,
        Shadowsocks2022,
        Trojan,
        WireGuard,
        Vmess,
        AnyTls,
        Masque,
        Chain,
        OpenVpn,
        OpenConnect,
        IkeV2,
        Ssh,
        Snell,
        NaiveProxy,
        Mieru,
        TrustTunnel,
        Tailscale,
        EasyTier,
        ZeroTier,
        NetBird,
        Nebula,
        L2tpIpsec,
        Pptp,
        SoftEther,
    ];
    let reg = default_dialer_registry();
    for proto in all_variants {
        assert_eq!(
            proto.is_dialable(),
            reg.is_protocol_dialable(proto.as_str()),
            "parity mismatch for {proto:?}"
        );
    }

    let caps = protocol_capabilities();
    assert_eq!(
        caps.dialable_protocols.len() + caps.descriptor_only_protocols.len(),
        caps.protocols.len()
    );

    let dir = unique_dir("protos-rpc");
    let handle = start_test_daemon(&dir, None).await;
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), Some("en".into()));
    let resp = client.call("protocols.list", json!({})).await;
    assert_eq!(resp.code, ResponseCode::Ok);
    let statuses = resp.facts["protocol_status"].as_array().unwrap();
    let is_dialable = |name: &str| -> bool {
        statuses
            .iter()
            .find(|e| e["name"] == Value::String(name.to_string()))
            .and_then(|e| e["dialable"].as_bool())
            .expect("missing protocol_status entry")
    };
    for p in [
        "anytls",
        "vless",
        "hysteria2",
        "trojan",
        "shadowsocks",
        "vmess_aead",
        "wireguard",
        "tuic",
        "ssh",
    ] {
        assert!(is_dialable(p), "{p} must be dialable=true");
    }
    for p in ["masque", "snell", "openvpn", "tailscale"] {
        assert!(!is_dialable(p), "{p} must be dialable=false");
    }

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
