//! Wave 12A Zero-Mock End-to-End Verification (Part 2):
//! 1. `network.recover` / `heal.network_changed` RPC flushes AnyTLS session pool, clears
//!    `BootstrapResolver` DNS cache, resets `Open` circuits to `HalfOpen`, matches
//!    `contracts/rpc-contract-vectors.json`, enforces taint guard & RSI #06 Serialize-only.
//! 2. RSI #09 `.bak` dual-generation recovery, `0600` perms, read-time control-char sanitization,
//!    and symlink/write-failure memory isolation.
//! 3. `HalfOpen` single-probe lifecycle & 10,000-iteration bounded memory soak test.

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{
    Actor, AdaptiveNodeScorer, AdaptiveScorerConfig, CircuitStateKind, ControlPlane, OutboundNode,
    OutboundProtocol, Profile, backup_path_for,
};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::{AnyTlsServer, BootstrapResolver, sha256_cert_fingerprint_hex};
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

async fn spawn_daemon(dir: PathBuf, mixed: bool) -> (DaemonHandle, DaemonClient) {
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: mixed.then(|| "127.0.0.1:0".parse().unwrap()),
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
async fn e2e_3_network_recover_rpc_pools_dns_circuits_contract_and_rsi06() {
    let echo = spawn_echo().await;
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let cert_pin = sha256_cert_fingerprint_hex(&cert_der);
    let anytls_srv = AnyTlsServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "recover-pw",
        cert_der,
        cert.signing_key.serialize_der(),
        vec![],
        Some(echo),
    )
    .await
    .unwrap();

    let dir = std::env::temp_dir().join(format!("flx-w12-recover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (handle, client) = spawn_daemon(dir.clone(), true).await;
    let mixed = handle.mixed_listen_addr.unwrap();

    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"HK-AnyTLS-Pool\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"recover-pw\"\n",
            "    sni: localhost\n",
            "    fingerprint: \"{}\"\n",
        ),
        anytls_srv.listen_addr.port(),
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
            json!({ "outbound": "HK-AnyTLS-Pool", "actor_kind": "human" }),
        )
        .await;

    let (hdr, mut s) = http_connect(mixed, "pool.example.test", 443).await;
    assert!(hdr.contains("200"));
    s.write_all(b"warm").await.unwrap();
    let mut b = [0u8; 4];
    s.read_exact(&mut b).await.unwrap();
    drop(s);

    BootstrapResolver::global()
        .record_success("relay.wave12.test", IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)));
    handle
        .runtime
        .adaptive_scorer
        .record_failure("US-Tripped-01");
    assert_eq!(
        handle
            .runtime
            .adaptive_scorer
            .circuit_state("US-Tripped-01"),
        CircuitStateKind::Open
    );

    let vectors_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    let vectors: Value =
        serde_json::from_str(&std::fs::read_to_string(&vectors_path).unwrap()).unwrap();
    let spec = &vectors["rpc_methods"]["network.recover"];

    let tainted = client
        .call("network.recover", spec["taint_rejection_params"].clone())
        .await;
    assert_eq!(tainted.code, ResponseCode::Unauthorized);

    let env = client
        .call("network.recover", spec["request_params"].clone())
        .await;
    assert_eq!(env.code, ResponseCode::Ok);
    let env_json = serde_json::to_value(&env).unwrap();
    for fk in spec["required_fact_keys"].as_array().unwrap() {
        let k = fk.as_str().unwrap();
        assert!(env_json["facts"].get(k).is_some(), "missing facts.{k}");
    }
    assert!(env.facts["cleared_sessions"].as_u64().unwrap() >= 1);
    assert!(env.facts["cleared_dns_entries"].as_u64().unwrap() >= 1);
    assert!(env.facts["reset_circuits"].as_u64().unwrap() >= 1);
    assert_eq!(BootstrapResolver::global().cache_len(), 0);
    assert_eq!(
        handle
            .runtime
            .adaptive_scorer
            .circuit_state("US-Tripped-01"),
        CircuitStateKind::HalfOpen
    );

    let alias_env = client
        .call(
            "heal.network_changed",
            json!({ "reason": "wifi_to_5g", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(alias_env.code, ResponseCode::Ok);

    // RSI #06 (L-017) Serialize-only source guard for all Wave 12A wire structs
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for (rel, types) in [
        (
            "../../crates/flx-core/src/routing/adaptive_region.rs",
            &["pub enum CircuitStateKind", "pub struct NodeHealthSnapshot"][..],
        ),
        (
            "../../crates/flx-core/src/config/persistence.rs",
            &["pub struct LoadRecoveryMeta"][..],
        ),
        (
            "../../crates/flx-daemon/src/handlers_wave12.rs",
            &["pub struct NetworkRecoverReport"][..],
        ),
    ] {
        let src = std::fs::read_to_string(manifest.join(rel)).unwrap();
        let lines: Vec<&str> = src.lines().collect();
        for ty in types {
            let idx = lines.iter().position(|l| l.contains(ty)).unwrap();
            assert!(
                !lines[idx.saturating_sub(4)..idx]
                    .iter()
                    .any(|l| l.contains("Deserialize"))
            );
        }
    }

    anytls_srv.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn e2e_4_rsi09_backup_recovery_sanitization_and_write_failure_isolation() {
    let dir = std::env::temp_dir().join(format!("flx-w12-rsi09-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let p_path = dir.join("profile.json");
    let p1 = Profile {
        selected_outbound: "US-Gen1".to_string(),
        ..Profile::default()
    };
    p1.save_to_file(&p_path).unwrap();
    let mut p2 = p1.clone();
    p2.selected_outbound = "US-Gen2".to_string();
    p2.save_to_file(&p_path).unwrap();
    let bak = backup_path_for(&p_path);
    assert!(bak.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&p_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(&bak).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::write(&p_path, "{corrupt_truncated").unwrap();
    let (recovered, meta) = Profile::load_from_file_with_recovery(&p_path).unwrap();
    assert!(meta.recovered_from_backup);
    assert_eq!(recovered.selected_outbound, "US-Gen1");

    // Read-time secondary sanitization strips control chars from server & group
    let mut dirty = Profile::default();
    let mut n = OutboundNode::new(
        "Dirty\nNode",
        OutboundProtocol::Trojan,
        "1.2.3.4\r\n",
        443,
        None,
        BTreeMap::new(),
    );
    n.group = Some("sub\x00\x07grp".to_string());
    dirty.nodes.push(n);
    dirty.save_to_file(&p_path).unwrap();
    let (cleaned, clean_meta) = Profile::load_from_file_with_recovery(&p_path).unwrap();
    assert!(!clean_meta.recovered_from_backup);
    assert!(clean_meta.sanitized_fields >= 3);
    let cn = cleaned
        .nodes
        .iter()
        .find(|x| x.name == "DirtyNode")
        .unwrap();
    assert_eq!(cn.server, "1.2.3.4");
    assert_eq!(cn.group.as_deref(), Some("subgrp"));

    // Symlink refusal + write-failure NEVER pollutes in-memory ControlPlane state
    #[cfg(unix)]
    {
        let target_real = dir.join("real.json");
        std::fs::write(&target_real, "{}").unwrap();
        let sym = dir.join("sym-profile.json");
        std::os::unix::fs::symlink(&target_real, &sym).unwrap();
        let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
        cp.set_profile_path(sym).await;
        assert!(
            cp.set_preferences(&Actor::Human("owner".into()), Some("dark"), None, "test")
                .await
                .is_err()
        );
        assert_eq!(cp.status().await.theme.as_str(), "system");
    }

    // Corrupt rules.json auto-recovers from rules.json.bak on daemon restart & audits recovery
    let ddir = dir.join("daemon");
    let (h1, c1) = spawn_daemon(ddir.clone(), false).await;
    for (id, pack) in [("rule-bak-1", "gemini"), ("rule-bak-2", "openai")] {
        assert_eq!(
            c1.call(
                "rules.set",
                json!({
                    "action": "upsert",
                    "id": id,
                    "condition": { "type": "service_pack", "id": pack },
                    "outbound": "auto:US",
                    "actor_kind": "human"
                })
            )
            .await
            .code,
            ResponseCode::Ok
        );
    }
    h1.shutdown().await;
    std::fs::write(ddir.join("rules.json"), "CORRUPT!").unwrap();

    let (h2, c2) = spawn_daemon(ddir.clone(), false).await;
    let rules = c2.call("rules.list", json!({})).await;
    assert!(
        rules.facts["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "rule-bak-1")
    );
    let audit = c2.call("audit.list", json!({})).await;
    assert!(
        audit.facts["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["stage"] == "rules_backup_recovered")
    );
    h2.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn e2e_5_adaptive_half_open_recovery_and_10000_iter_bounded_soak() {
    let scorer = AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        max_nodes: 128,
        failure_threshold: 1,
        base_cooldown: Duration::from_millis(40),
        max_cooldown: Duration::from_millis(160),
        ema_alpha: 0.30,
        half_open_probe_timeout: Duration::from_secs(5),
    });

    scorer.record_success("US-Node-A", 20);
    scorer.record_failure("US-Node-A");
    assert_eq!(scorer.circuit_state("US-Node-A"), CircuitStateKind::Open);
    assert!(!scorer.try_begin_attempt("US-Node-A"));
    std::thread::sleep(Duration::from_millis(55));
    assert_eq!(
        scorer.circuit_state("US-Node-A"),
        CircuitStateKind::HalfOpen
    );
    assert!(scorer.try_begin_attempt("US-Node-A"));
    assert!(!scorer.try_begin_attempt("US-Node-A"));
    scorer.record_success("US-Node-A", 18);
    assert_eq!(scorer.circuit_state("US-Node-A"), CircuitStateKind::Closed);
    assert!(scorer.composite_score("US-Node-A", None) > 400.0);

    let lat: HashMap<String, u64> = HashMap::new();
    for i in 0..10_000usize {
        let name = format!("node-{}", i % 2500);
        if i % 5 == 0 {
            scorer.record_failure(&name);
        } else {
            scorer.record_success(&name, ((i % 120) + 5) as u64);
        }
        let batch = vec![
            format!("node-{}", i % 2500),
            format!("node-{}", (i + 1) % 2500),
            format!("node-{}", (i + 2) % 2500),
        ];
        let _ranked = scorer.rank_runnable_candidates(&batch, &lat);
        if i % 1000 == 0 {
            let _ = scorer.reset_for_network_recovery();
            assert!(scorer.tracked_count() <= 128);
        }
    }
    assert!(scorer.tracked_count() <= 128);
}
