//! Wave 13A Zero-Mock Unified Anti-Leak DNS & Fake-IP Daemon E2E Suite (`flx-daemon`):
//! 1. Private `*.flx.mesh` & `custom_records` resolution (zero Fake-IP hijack / zero leak).
//! 2. Domestic `china_direct` split + cache hit + `network.recover` cache flush preserving
//!    private records & active Fake-IP mappings.
//! 3. Bounded-LRU Fake-IP `198.18.0.0/15` (5,000 allocations <= 4,096 cap) + `MixedInbound`
//!    Fake-IP reverse-lookup restoring `gemini.google.com` to match `gemini` service pack rule.
//! 4. `dns.resolve` & `dns.stats` contract vector check (`contracts/rpc-contract-vectors.json`)
//!    + RSI #06 (L-017) zero-trust Serialize-only source guard.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_core::{DnsUpstreamRoute, UnifiedDnsEngine};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::{BrutalConfig, Hysteria2Server, sha256_cert_fingerprint_hex};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn spawn_echo() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = sock.read(&mut buf).await {
                    if n == 0 || sock.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

async fn spawn_daemon(dir: PathBuf) -> (DaemonHandle, DaemonClient) {
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (handle, client)
}

async fn http_connect(mixed: SocketAddr, host: &str, port: u16) -> (String, TcpStream) {
    let mut s = TcpStream::connect(mixed).await.unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut hdr = Vec::new();
    let mut b = [0u8; 1];
    while !hdr.ends_with(b"\r\n\r\n") {
        if s.read_exact(&mut b).await.is_err() {
            break;
        }
        hdr.push(b[0]);
    }
    (String::from_utf8_lossy(&hdr).into_owned(), s)
}

#[tokio::test]
async fn e2e_unified_dns_mesh_fakeip_reverse_gemini_lru_and_contract_vectors() {
    let echo = spawn_echo().await;
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let cert_pin = sha256_cert_fingerprint_hex(&cert_der);
    let hy2_srv = Hysteria2Server::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "hy2-dns-pw",
        BrutalConfig::default(),
        cert_der,
        cert.signing_key.serialize_der(),
        Some(echo),
    )
    .await
    .unwrap();

    let dir = std::env::temp_dir().join(format!("flx-w13-dns-{}", std::process::id()));
    let (handle, client) = spawn_daemon(dir.clone()).await;
    let mixed = handle.mixed_listen_addr.unwrap();

    // Register private Mesh peer & custom intranet record on UnifiedDnsEngine
    handle
        .runtime
        .dns
        .register_mesh_peer("nas", IpAddr::V4(Ipv4Addr::new(100, 64, 0, 42)))
        .unwrap();
    handle
        .runtime
        .dns
        .set_custom_record(
            "nas.home.internal",
            IpAddr::V4(Ipv4Addr::new(192, 168, 50, 10)),
        )
        .unwrap();

    // 1. Private `*.flx.mesh` & `custom_records` resolve locally with ZERO Fake-IP hijack
    let mesh_res = client
        .call("dns.resolve", json!({ "domain": "nas.flx.mesh" }))
        .await;
    assert_eq!(mesh_res.code, ResponseCode::Ok);
    assert_eq!(mesh_res.facts["resolution"]["ip"], json!("100.64.0.42"));
    assert_eq!(
        mesh_res.facts["resolution"]["source"],
        json!("mesh_private")
    );
    assert_eq!(mesh_res.facts["resolution"]["fake_ip"], json!(false));

    let custom_res = client
        .call("dns.resolve", json!({ "domain": "nas.home.internal" }))
        .await;
    assert_eq!(custom_res.code, ResponseCode::Ok);
    assert_eq!(custom_res.facts["resolution"]["ip"], json!("192.168.50.10"));
    assert_eq!(
        custom_res.facts["resolution"]["source"],
        json!("custom_record")
    );
    assert_eq!(custom_res.facts["resolution"]["fake_ip"], json!(false));

    // Unknown private/mesh domains fail closed (never leaked or hijacked into Fake-IP)
    assert_eq!(
        client
            .call("dns.resolve", json!({ "domain": "ghost.flx.mesh" }))
            .await
            .code,
        ResponseCode::NotFound
    );
    assert_eq!(
        client
            .call("dns.resolve", json!({ "domain": "printer.home.internal" }))
            .await
            .code,
        ResponseCode::NotFound
    );

    // 2. Domestic `china_direct` split + cache hit + `network.recover` flush preserves private & Fake-IP
    let cn_res = client
        .call("dns.resolve", json!({ "domain": "www.baidu.com" }))
        .await;
    assert_eq!(cn_res.code, ResponseCode::Ok);
    assert_eq!(cn_res.facts["resolution"]["fake_ip"], json!(false));
    assert_eq!(
        cn_res.facts["resolution"]["upstream_route"],
        json!("china_direct")
    );
    assert_eq!(
        cn_res.facts["resolution"]["matched_service_pack"],
        json!("china_direct")
    );
    handle
        .runtime
        .dns
        .insert_cache(
            "www.baidu.com",
            IpAddr::V4(Ipv4Addr::new(110, 242, 68, 66)),
            DnsUpstreamRoute::ChinaDirect,
            60,
        )
        .unwrap();
    let cn_hit = client
        .call("dns.resolve", json!({ "domain": "www.baidu.com" }))
        .await;
    assert_eq!(cn_hit.facts["resolution"]["cache_hit"], json!(true));
    assert_eq!(cn_hit.facts["resolution"]["ip"], json!("110.242.68.66"));

    // 3. `dns.resolve` & `dns.stats` match authoritative `contracts/rpc-contract-vectors.json`
    let vectors_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    let vectors: Value =
        serde_json::from_str(&std::fs::read_to_string(&vectors_path).unwrap()).unwrap();

    let res_spec = &vectors["rpc_methods"]["dns.resolve"];
    let gem_env = client
        .call("dns.resolve", res_spec["request_params"].clone())
        .await;
    assert_eq!(gem_env.code, ResponseCode::Ok);
    let gem_json = serde_json::to_value(&gem_env).unwrap();
    for fk in res_spec["required_fact_keys"].as_array().unwrap() {
        assert!(gem_json["facts"].get(fk.as_str().unwrap()).is_some());
    }
    for nk in res_spec["required_nested_keys"]["resolution"]
        .as_array()
        .unwrap()
    {
        assert!(
            gem_json["facts"]["resolution"]
                .get(nk.as_str().unwrap())
                .is_some()
        );
    }
    let fake_ip_str = gem_env.facts["resolution"]["ip"].as_str().unwrap();
    let fake_v4: Ipv4Addr = fake_ip_str.parse().unwrap();
    assert!(fake_v4.octets()[0] == 198 && (fake_v4.octets()[1] == 18 || fake_v4.octets()[1] == 19));
    assert_eq!(gem_env.facts["resolution"]["fake_ip"], json!(true));
    assert_eq!(
        gem_env.facts["resolution"]["matched_service_pack"],
        json!("gemini")
    );

    // 4. `network.recover` flushes response cache while preserving private & Fake-IP mappings
    let rec = client
        .call(
            "network.recover",
            json!({ "reason": "wifi_roam", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(rec.code, ResponseCode::Ok);
    assert!(rec.facts["cleared_unified_dns_cache"].as_u64().unwrap() >= 1);
    assert_eq!(
        handle
            .runtime
            .dns
            .reverse_lookup_fake_ip(fake_v4)
            .as_deref(),
        Some("gemini.google.com")
    );
    assert_eq!(
        client
            .call("dns.resolve", json!({ "domain": "nas.flx.mesh" }))
            .await
            .facts["resolution"]["ip"],
        json!("100.64.0.42")
    );

    // 5. `MixedInbound` receives Fake-IP `198.18.x.y:443` -> reverse-lookups `gemini.google.com` ->
    //    hits `service_pack: gemini -> US-Hy2-Gemini` (while default outbound is `reject`!)
    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"US-Hy2-Gemini\"\n",
            "    type: hysteria2\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"hy2-dns-pw\"\n",
            "    sni: localhost\n",
            "    pin-sha256: \"{}\"\n",
        ),
        hy2_srv.listen_addr.port(),
        cert_pin
    );
    client
        .call(
            "nodes.import",
            json!({ "payload": yaml, "actor_kind": "human" }),
        )
        .await;
    client
        .call(
            "node.select",
            json!({ "outbound": "reject", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "action": "upsert",
                    "id": "rule-gemini-hy2",
                    "condition": { "type": "service_pack", "id": "gemini" },
                    "outbound": "US-Hy2-Gemini",
                    "actor_kind": "human"
                })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let (hdr, mut s) = http_connect(mixed, fake_ip_str, 443).await;
    assert!(
        hdr.contains("200"),
        "MixedInbound Fake-IP reverse-lookup must match gemini rule, got {hdr}"
    );
    s.write_all(b"fakeip-gemini-ok!").await.unwrap();
    let mut got = [0u8; 17];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"fakeip-gemini-ok!");
    drop(s);
    assert_eq!(hy2_srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 6. `dns.stats` contract vector check
    let stats_spec = &vectors["rpc_methods"]["dns.stats"];
    let stats_env = client
        .call("dns.stats", stats_spec["request_params"].clone())
        .await;
    assert_eq!(stats_env.code, ResponseCode::Ok);
    let stats_json = serde_json::to_value(&stats_env).unwrap();
    for fk in stats_spec["required_fact_keys"].as_array().unwrap() {
        assert!(stats_json["facts"].get(fk.as_str().unwrap()).is_some());
    }
    for nk in stats_spec["required_nested_keys"]["dns"]
        .as_array()
        .unwrap()
    {
        assert!(
            stats_json["facts"]["dns"]
                .get(nk.as_str().unwrap())
                .is_some()
        );
    }
    assert_eq!(
        stats_env.facts["dns"]["fake_ip_cidr"],
        json!("198.18.0.0/15")
    );
    assert_eq!(stats_env.facts["dns"]["fake_ip_capacity"], json!(4096));

    // 7. Bounded LRU capacity test: 5,000 allocations strictly bounded at 4,096
    let engine = UnifiedDnsEngine::default();
    let mut last_ip = Ipv4Addr::UNSPECIFIED;
    for i in 0..5_000usize {
        let dom = format!("host-{i}.overseas.example");
        let out = engine.resolve(&dom).unwrap();
        assert!(out.fake_ip);
        if let Some(IpAddr::V4(v4)) = out.ip {
            last_ip = v4;
        }
    }
    let st = engine.stats();
    assert_eq!(st.fake_ip_entries, 4096);
    assert_eq!(st.fake_ip_evictions, 904);
    assert_eq!(
        engine.reverse_lookup_fake_ip(last_ip).as_deref(),
        Some("host-4999.overseas.example")
    );

    // 8. RSI #06 (L-017) zero-trust Serialize-only source guard for all Wave 13A DNS structs
    let dns_types_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/flx-core/src/dns/types.rs");
    let src = std::fs::read_to_string(&dns_types_path).unwrap();
    let lines: Vec<&str> = src.lines().collect();
    for ty in [
        "pub enum DnsResolutionSource",
        "pub enum DnsUpstreamRoute",
        "pub struct DnsResolveOutcome",
        "pub struct DnsEngineStats",
    ] {
        let idx = lines.iter().position(|l| l.contains(ty)).unwrap();
        assert!(
            !lines[idx.saturating_sub(4)..idx]
                .iter()
                .any(|l| l.contains("Deserialize")),
            "RSI #06 violation: {ty} must not derive Deserialize"
        );
    }

    hy2_srv.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
