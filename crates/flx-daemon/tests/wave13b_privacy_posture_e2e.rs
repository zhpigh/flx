//! Wave 13B Zero-Mock Daemon E2E Suite (`flx-daemon`):
//! 1. Read-only `privacy.posture` UDS RPC verified 1:1 against `contracts/rpc-contract-vectors.json`
//!    + L-010 fail-closed context guard.
//! 2. `WireGuardDialer` registered in `DialerRegistry` (reusing `boringtun`, AmneziaWG options,
//!    real UDP Noise_IKpsk2 handshake via `bind_peer()`, zero silent downgrade to `direct`).
//! 3. RSI #06 (L-017) zero-trust Serialize-only static source guard across all Wave 13B structs.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::{CryptoSuiteId, OutboundError, OutboundNode, OutboundProtocol, TargetAddr};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::{
    AmneziaWgConfig, WireGuardOutbound, WireGuardPeer, build_proto_outbound,
    build_test_ipv4_packet, default_dialer_registry, generate_wg_keypair,
};
use serde_json::{Value, json};

#[tokio::test]
async fn e2e_privacy_posture_rpc_contract_vector_and_l010_context_guard() {
    let dir = std::env::temp_dir().join(format!("flx-w13b-posture-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));

    // 1. Load authoritative `contracts/rpc-contract-vectors.json` and assert 1:1 parity.
    let vectors_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    let vectors: Value =
        serde_json::from_str(&std::fs::read_to_string(&vectors_path).unwrap()).unwrap();
    let spec = &vectors["rpc_methods"]["privacy.posture"];

    let env = client
        .call("privacy.posture", spec["request_params"].clone())
        .await;
    assert_eq!(env.code, ResponseCode::Ok);
    let env_json = serde_json::to_value(&env).unwrap();

    for req_field in vectors["envelope_required_fields"].as_array().unwrap() {
        let k = req_field.as_str().unwrap();
        assert!(
            env_json.get(k).is_some(),
            "privacy.posture missing envelope field {k}"
        );
    }
    for fk in spec["required_fact_keys"].as_array().unwrap() {
        let k = fk.as_str().unwrap();
        assert!(
            env_json["facts"].get(k).is_some(),
            "privacy.posture missing facts.{k}"
        );
    }
    for nk in spec["required_nested_keys"]["posture"].as_array().unwrap() {
        let k = nk.as_str().unwrap();
        assert!(
            env_json["facts"]["posture"].get(k).is_some(),
            "privacy.posture missing facts.posture.{k}"
        );
    }
    for (k, expected) in spec["expected_posture_values"].as_object().unwrap() {
        assert_eq!(
            env_json["facts"]["posture"][k], *expected,
            "privacy.posture posture.{k} drift"
        );
    }

    let suites: Vec<&str> = env_json["facts"]["posture"]["crypto_suites"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(suites.contains(&"x25519_chacha20_blake3"));
    assert!(suites.contains(&"x25519_mlkem1024_hybrid"));
    assert!(suites.contains(&"noise_ik_psk2"));

    // 2. L-010 fail-closed context validation: malformed `trust` or `client_plane` MUST reject.
    let bad_trust = client
        .call("privacy.posture", json!({ "trust": 12345 }))
        .await;
    assert_eq!(bad_trust.code, ResponseCode::InvalidArgument);
    let bad_plane = client
        .call(
            "privacy.posture",
            json!({ "client_plane": "unknown_plane" }),
        )
        .await;
    assert_eq!(bad_plane.code, ResponseCode::InvalidArgument);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn e2e_wireguard_dialer_registry_boringtun_handshake_and_fail_closed_no_direct_downgrade() {
    let reg = default_dialer_registry();
    for key in ["wireguard", "wg", "amnezia_wg", "awg"] {
        let dialer = reg
            .get(key)
            .unwrap_or_else(|| panic!("WireGuard dialer alias '{key}' missing"));
        assert_eq!(dialer.protocol_id(), "wireguard");
        assert_eq!(dialer.descriptor().crypto_suite, CryptoSuiteId::NoiseIkPsk2);
        assert_eq!(
            dialer.descriptor().evolution_crypto_slot,
            CryptoSuiteId::X25519MlKem1024Hybrid
        );
    }

    // 1. Real loopback UDP Noise_IKpsk2 handshake + L3 IPv4 packet exchange through
    //    `WireGuardOutbound::from_node` (reusing `boringtun` + AmneziaWG config parsing).
    let (cli_priv, cli_pub) = generate_wg_keypair().unwrap();
    let (srv_priv, srv_pub) = generate_wg_keypair().unwrap();
    let psk = [0x5Au8; 32];
    let amnezia = AmneziaWgConfig::sample_obfuscation();

    let mut server = WireGuardPeer::bind(
        ([127, 0, 0, 1], 0).into(),
        ([127, 0, 0, 1], 1).into(),
        srv_priv,
        cli_pub,
        Some(psk),
        Some(amnezia.clone()),
    )
    .await
    .unwrap();
    let srv_addr = server.local_addr().unwrap();

    let mut opts = BTreeMap::new();
    opts.insert("private_key".into(), STANDARD.encode(cli_priv));
    opts.insert("peer_public_key".into(), STANDARD.encode(srv_pub));
    opts.insert("preshared_key".into(), STANDARD.encode(psk));
    opts.insert("jc".into(), amnezia.jc.to_string());
    opts.insert("jmin".into(), amnezia.jmin.to_string());
    opts.insert("jmax".into(), amnezia.jmax.to_string());
    opts.insert("s1".into(), amnezia.s1.to_string());
    opts.insert("s2".into(), amnezia.s2.to_string());
    opts.insert("h1".into(), amnezia.h1.to_string());
    opts.insert("h2".into(), amnezia.h2.to_string());
    opts.insert("h3".into(), amnezia.h3.to_string());
    opts.insert("h4".into(), amnezia.h4.to_string());

    let node = OutboundNode::new(
        "WG-Amnezia-Loopback",
        OutboundProtocol::WireGuard,
        "127.0.0.1",
        srv_addr.port(),
        None,
        opts,
    );
    let dialer = reg.resolve_for_node(&node).unwrap();
    assert_eq!(dialer.protocol_id(), "wireguard");
    let outbound = build_proto_outbound(&node);
    assert_eq!(outbound.protocol(), OutboundProtocol::WireGuard);

    let wg = WireGuardOutbound::from_node(&node).unwrap();
    assert_eq!(wg.amnezia(), Some(&amnezia));
    let mut client_peer = wg.bind_peer(([127, 0, 0, 1], 0).into()).await.unwrap();
    let cli_addr = client_peer.local_addr().unwrap();
    server.set_peer_addr(cli_addr);

    let srv_task = tokio::spawn(async move {
        // Complete handshake + receive L3 IPv4 packet
        let mut received = Vec::new();
        for _ in 0..16 {
            if let Some(pkt) = server.step_receive().await.unwrap() {
                received = pkt;
                break;
            }
        }
        received
    });

    client_peer.initiate_handshake().await.unwrap();
    // Receive handshake response before transmitting data
    let _ = tokio::time::timeout(Duration::from_secs(2), client_peer.step_receive()).await;
    let test_ipv4 = build_test_ipv4_packet([10, 8, 0, 2], [10, 8, 0, 1], b"wg-dialer-boringtun-ok");
    client_peer.send_ip_packet(&test_ipv4).await.unwrap();
    let got_ipv4 = tokio::time::timeout(Duration::from_secs(3), srv_task)
        .await
        .expect("WireGuard loopback handshake timeout")
        .unwrap();
    assert_eq!(got_ipv4, test_ipv4);

    // 2. Fail-closed negative controls: missing/all-zero keys MUST fail build and NEVER silently
    //    downgrade to `direct`!
    let bad_node = OutboundNode::new(
        "WG-Bad-Keys",
        OutboundProtocol::WireGuard,
        "127.0.0.1",
        51820,
        None,
        BTreeMap::new(),
    );
    assert!(reg.get("wireguard").unwrap().build(&bad_node).is_err());
    let fallback_out = build_proto_outbound(&bad_node);
    assert_eq!(fallback_out.protocol(), OutboundProtocol::WireGuard);
    let err = match fallback_out
        .connect(&TargetAddr::Domain("example.com".into(), 443))
        .await
    {
        Err(e) => e,
        Ok(_) => panic!("malformed WireGuard node must fail closed, never connect"),
    };
    assert!(
        matches!(
            err,
            OutboundError::ProtocolDescriptorOnly(OutboundProtocol::WireGuard)
        ),
        "malformed WireGuard node must fail closed as descriptor-only, never silent direct: {err}"
    );
}

#[test]
fn wave13b_rsi06_zero_trust_serialize_only_source_guard() {
    let checks: &[(&str, &[&str])] = &[
        (
            "../../crates/flx-daemon/src/handlers_wave13.rs",
            &["pub struct PrivacyPostureSnapshot"],
        ),
        (
            "../../crates/flx-mesh/src/ratchet_wire.rs",
            &["pub struct RatchetStats"],
        ),
        (
            "../../crates/flx-mesh/src/fec/block.rs",
            &["pub struct FecDecoderStats"],
        ),
        (
            "../../crates/flx-proto/src/zero_oracle.rs",
            &["pub struct ProbeGuardStats"],
        ),
    ];

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for (rel_path, types) in checks {
        let src = std::fs::read_to_string(manifest.join(rel_path))
            .unwrap_or_else(|e| panic!("failed reading {rel_path}: {e}"));
        let lines: Vec<&str> = src.lines().collect();
        for ty in *types {
            let idx = lines
                .iter()
                .position(|l| l.contains(ty))
                .unwrap_or_else(|| panic!("missing {ty} in {rel_path}"));
            let window = &lines[idx.saturating_sub(4)..idx];
            assert!(
                !window.iter().any(|l| l.contains("Deserialize")),
                "RSI #06 / L-017 violation: {ty} in {rel_path} must not derive Deserialize"
            );
        }
    }
}
