//! Wave 21 Zero-Mock Daemon Security, Self-Healing & Cross-Plane Contract Regression Suite:
//! - P1-1: `sub.fetch` uses `curl -K -` stdin config (no token in argv) & rejects forbidden URL chars
//! - P1-3: Web Share `verify_and_consume_pin` checks PIN in constant time BEFORE `consumed`
//! - P1-4: `pair.approve`/`pair.reject` accept `flx://peer/...`; `pair.inspect` rejects `untrusted_external`
//! - P2-4: `mesh.sub_sync_respond`/`revoke` reject invalid slug / peer_id
//! - P2-5: `DaemonClient` rejects duplicate JSON keys in server responses
//! - P2-6: OpenWrt install script uses `curl -q --proto '=https' --tlsv1.2 -fsSL --`
//! - Wave 21 `heal.status` / `status` / `sub.list` expose `quarantined_count`, `healthy_count`, `dns_health`
//! - Cross-plane zero-drift check against `contracts/transfer-contract-vectors.json` & `contracts/rpc-contract-vectors.json`

use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{ClientPlane, ControlPlane, OutboundNode, OutboundProtocol, Profile, QosClass};
use flx_daemon::{
    DaemonClient, DaemonRuntime, RpcRequest, WebShareHandle, WebShareMode,
    dispatch_rpc_with_runtime,
};
use flx_i18n::ResponseCode;
use flx_mesh::{
    DEFAULT_CHUNK_SIZE_BYTES, SOVEREIGN_TRANSFER_SCHEMA_V1, UntrustedTransferManifestDto,
    compute_blake3_root, encode_hex,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UnixListener};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("flx-w21-d-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

async fn rpc(rt: &DaemonRuntime, method: &str, params: Value) -> flx_i18n::ResponseEnvelope {
    dispatch_rpc_with_runtime(
        rt,
        &RpcRequest {
            jsonrpc: "2.0".to_string(),
            id: json!(1),
            method: method.to_string(),
            params,
            token: None,
            locale: Some("en".to_string()),
        },
    )
    .await
}

async fn http_get_raw(addr: std::net::SocketAddr, path: &str, pin: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nX-Flx-Pin: {pin}\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out).await;
    String::from_utf8_lossy(&out).into_owned()
}

#[tokio::test]
async fn p1_1_sub_fetch_uses_stdin_config_and_rejects_forbidden_url_chars() {
    let sub_fetch_src =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sub_fetch.rs"))
            .unwrap();
    assert!(sub_fetch_src.contains("\"-K\""));
    assert!(!sub_fetch_src.contains("\"--\",\n        url"));

    // Real local HTTP server with secret token in query string
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut req_buf = [0u8; 1024];
            let _ = sock.read(&mut req_buf).await;
            let body = "vless://uuid-1@203.0.113.10:443?security=reality#US-Stdin-OK\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });

    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);
    rt.set_allow_loopback_sub_fetch_for_test(true);

    let ok_res = rpc(
        &rt,
        "sub.fetch",
        json!({
            "url": format!("http://{addr}/sub?token=SECRET_NEVER_IN_ARGV"),
            "group": "stdin-sub",
            "timeout_secs": 5,
            "actor_kind": "human",
            "actor_id": "owner"
        }),
    )
    .await;
    assert_eq!(ok_res.code, ResponseCode::Ok);
    assert_eq!(ok_res.facts["imported_count"], 1);

    // URL with quote must be rejected before spawning curl
    let bad_res = rpc(
        &rt,
        "sub.fetch",
        json!({
            "url": format!("http://{addr}/sub?token=a\"b"),
            "group": "bad-sub",
            "timeout_secs": 5,
            "actor_kind": "human",
            "actor_id": "owner"
        }),
    )
    .await;
    assert_eq!(bad_res.code, ResponseCode::InvalidArgument);
    srv.abort();
}

#[tokio::test]
async fn p1_3_web_share_never_leaks_already_consumed_on_wrong_pin() {
    let dir = temp_dir("p13-ws");
    // 4 MiB file so we can keep an authenticated download in-flight (active == true && consumed == true)
    fs::write(dir.join("share.bin"), vec![0x5Au8; 4 * 1024 * 1024]).unwrap();

    let (mut handle, created) = WebShareHandle::start(
        dir.clone(),
        WebShareMode::Download,
        Some("share.bin".into()),
        30,
        false,
    )
    .await
    .unwrap();

    // 1. Wrong PIN before consumption -> 403 Forbidden (attempts_remaining = 4)
    let r_wrong1 = http_get_raw(created.listen_addr, "/download", "000000").await;
    assert!(r_wrong1.starts_with("HTTP/1.1 403 Forbidden"));
    assert!(r_wrong1.contains("\"attempts_remaining\":4"));

    // 2. Legitimate client starts download with valid PIN, reading only initial bytes so transfer stays in-flight
    let mut leg = TcpStream::connect(created.listen_addr).await.unwrap();
    let req = format!(
        "GET /download HTTP/1.1\r\nHost: {}\r\nX-Flx-Pin: {}\r\nConnection: close\r\n\r\n",
        created.listen_addr,
        created.pin.as_str()
    );
    leg.write_all(req.as_bytes()).await.unwrap();
    let mut hdr_peek = [0u8; 64];
    let n = leg.read(&mut hdr_peek).await.unwrap();
    assert!(String::from_utf8_lossy(&hdr_peek[..n]).starts_with("HTTP/1.1 200 OK"));

    // 3. While active && consumed, unauthenticated wrong PIN MUST get 403 Forbidden (NEVER 410 Gone!)
    let r_wrong_during = http_get_raw(created.listen_addr, "/download", "999999").await;
    assert!(
        r_wrong_during.starts_with("HTTP/1.1 403 Forbidden"),
        "wrong PIN during active consumed download must be 403 Forbidden, got: {r_wrong_during}"
    );
    assert!(r_wrong_during.contains("\"attempts_remaining\":3"));

    // 4. Correct PIN replay during active consumed download gets 410 Gone
    let r_replay_valid = http_get_raw(created.listen_addr, "/download", &created.pin).await;
    assert!(
        r_replay_valid.starts_with("HTTP/1.1 410 Gone"),
        "valid PIN replay must get 410 Gone, got: {r_replay_valid}"
    );

    drop(leg);
    handle.stop("test_done").await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p1_4_and_p2_4_pair_peer_id_inspect_taint_and_sub_share_slugs() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);

    let created = rpc(
        &rt,
        "pair.create",
        json!({ "actor_kind": "human", "actor_id": "owner" }),
    )
    .await;
    assert_eq!(created.code, ResponseCode::Ok);
    let short_code = created.facts["short_code"].as_str().unwrap().to_string();

    // P1-4a: pair.inspect rejects untrusted_external fail-closed (no local short-code oracle)
    let untrusted_inspect = rpc(
        &rt,
        "pair.inspect",
        json!({ "code": short_code, "trust": "untrusted_external" }),
    )
    .await;
    assert_eq!(untrusted_inspect.code, ResponseCode::Unauthorized);

    // Trusted inspect still works
    let trusted_inspect = rpc(&rt, "pair.inspect", json!({ "code": short_code })).await;
    assert_eq!(trusted_inspect.code, ResponseCode::Ok);
    assert_eq!(trusted_inspect.facts["matches_local_device"], true);

    // P1-4b: pair.approve and pair.reject accept `flx://peer/<64-hex>` via `peer_id`
    let pubkey1 = "11".repeat(32);
    let req1 = rpc(
        &rt,
        "pair.request",
        json!({ "code": short_code, "peer_pubkey_hex": pubkey1, "device_name": "mac-a" }),
    )
    .await;
    assert_eq!(req1.code, ResponseCode::Ok);
    let peer_id1 = req1.facts["request"]["peer_id"].as_str().unwrap();
    assert!(peer_id1.starts_with("flx://peer/"));

    let approved = rpc(
        &rt,
        "pair.approve",
        json!({ "peer_id": peer_id1, "actor_kind": "human", "actor_id": "owner" }),
    )
    .await;
    assert_eq!(approved.code, ResponseCode::Ok);

    let pubkey2 = "22".repeat(32);
    let req2 = rpc(
        &rt,
        "pair.request",
        json!({ "code": short_code, "peer_pubkey_hex": pubkey2, "device_name": "mac-b" }),
    )
    .await;
    assert_eq!(req2.code, ResponseCode::Ok);
    let peer_id2 = req2.facts["request"]["peer_id"].as_str().unwrap();
    let rejected = rpc(
        &rt,
        "pair.reject",
        json!({ "peer_id": peer_id2, "actor_kind": "human", "actor_id": "owner" }),
    )
    .await;
    assert_eq!(rejected.code, ResponseCode::Ok);

    // P2-4: mesh.sub_sync_respond & revoke reject invalid slug / peer_id
    for (method, params) in [
        (
            "mesh.sub_sync_respond",
            json!({ "request_id": "../bad", "mode": "nodes_only", "actor_kind": "human", "actor_id": "owner" }),
        ),
        (
            "mesh.sub_sync_revoke",
            json!({ "grant_id": "../bad", "actor_kind": "human", "actor_id": "owner" }),
        ),
        (
            "mesh.sub_sync_revoke",
            json!({ "peer_id": "../bad", "actor_kind": "human", "actor_id": "owner" }),
        ),
    ] {
        assert_eq!(
            rpc(&rt, method, params).await.code,
            ResponseCode::InvalidArgument
        );
    }
}

#[tokio::test]
async fn p2_5_daemon_client_rejects_duplicate_json_keys_and_p2_6_script_hardened() {
    let dir = temp_dir("p25-uds");
    let sock_path = dir.join("dup.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();
    let srv = tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let (r, mut w) = stream.into_split();
            let mut line = String::new();
            let _ = BufReader::new(r).read_line(&mut line).await;
            let dup_resp = r#"{"jsonrpc":"2.0","id":1,"id":2,"result":{"ok":true,"code":"OK","retryable":false,"facts":{},"active_locale":"en","direction":"ltr","message_key":"status.connected","params":{},"message":"ok"}}"#;
            let _ = w.write_all(dup_resp.as_bytes()).await;
            let _ = w.write_all(b"\n").await;
        }
    });

    let client = DaemonClient::new(&sock_path, "tok".into(), Some("en".into()));
    let env = client.call("status", json!({})).await;
    assert!(!env.ok);
    assert_eq!(env.code, ResponseCode::InternalError);
    srv.abort();
    let _ = fs::remove_dir_all(&dir);

    // P2-6: OpenWrt install script curl hardening
    let script_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging/openwrt/asuswrt-merlin-entware-install.sh");
    let script = fs::read_to_string(script_path).unwrap();
    assert!(script.contains("curl -q --proto '=https' --tlsv1.2 -fsSL --"));
}

fn make_proxy(name: &str, server: &str, group: &str, rtt: u64) -> OutboundNode {
    OutboundNode {
        name: name.into(),
        protocol: OutboundProtocol::Vless,
        server: server.into(),
        port: 443,
        credential_ref: None,
        group: Some(group.into()),
        last_rtt_ms: Some(rtt),
        transport_options: Default::default(),
    }
}

#[tokio::test]
async fn wave21_heal_status_quarantine_dns_and_cross_plane_contracts_zero_drift() {
    let mut profile = Profile::default();
    profile
        .nodes
        .push(make_proxy("US-Good-1", "203.0.113.10", "sub-a", 30));
    profile
        .nodes
        .push(make_proxy("US-Bad-1", "203.0.113.11", "sub-b", 40));
    let cp = ControlPlane::new(profile, Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);
    rt.adaptive_scorer.record_success("US-Good-1", 30);
    for _ in 0..3 {
        rt.adaptive_scorer.record_failure("US-Bad-1");
    }
    let _ = rt
        .dns
        .watchdog()
        .observe_upstream_answer(IpAddr::V4(Ipv4Addr::new(198, 18, 0, 9)), true);

    let st = rpc(&rt, "status", json!({})).await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["healthy_count"], 1);
    assert_eq!(st.facts["quarantined_count"], 1);
    assert_eq!(st.facts["dns_health"]["state"], "fallback_bootstrap");

    let hs = rpc(&rt, "heal.status", json!({})).await;
    assert_eq!(hs.code, ResponseCode::Ok);
    assert_eq!(hs.facts["healthy_count"], 1);
    assert_eq!(hs.facts["quarantined_count"], 1);
    assert_eq!(hs.facts["dns_health"]["using_bootstrap_fallback"], true);

    let sl = rpc(&rt, "sub.list", json!({})).await;
    assert_eq!(sl.code, ResponseCode::Ok);
    assert_eq!(sl.facts["healthy_count"], 1);
    assert_eq!(sl.facts["quarantined_count"], 1);

    // Cross-plane zero-drift check 1: sovereign.transfer.v1 authoritative vectors
    let root_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tv: Value = serde_json::from_str(
        &fs::read_to_string(root_dir.join("contracts/transfer-contract-vectors.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(tv["schema_version"], SOVEREIGN_TRANSFER_SCHEMA_V1);
    let c0 = vec![0x11u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let c1 = vec![0x22u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let c2 = vec![0x33u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let expected_root = encode_hex(&compute_blake3_root(&[
        *blake3::hash(&c0).as_bytes(),
        *blake3::hash(&c1).as_bytes(),
        *blake3::hash(&c2).as_bytes(),
    ]));
    assert_eq!(
        tv["deterministic_blake3_anchor"]["blake3_root"],
        expected_root
    );
    for pv in tv["positive_vectors"].as_array().unwrap() {
        let dto: UntrustedTransferManifestDto =
            serde_json::from_value(pv["manifest"].clone()).unwrap();
        assert!(dto.into_validated_manifest(None).is_ok());
    }

    // Cross-plane zero-drift check 2: rpc-contract-vectors.json + ori Stage 17B/19A
    let rv: Value = serde_json::from_str(
        &fs::read_to_string(root_dir.join("contracts/rpc-contract-vectors.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(rv["$schema_version"], "flx-rpc-contract-v1");
    for (plane, qos) in rv["ori_stage17b_19a_compat"]["bus_plane_qos_mapping"]
        .as_object()
        .unwrap()
    {
        assert!(ClientPlane::parse(plane).is_some());
        assert!(QosClass::parse(qos.as_str().unwrap()).is_some());
    }
    let intent_res = rpc(
        &rt,
        "intent.connect",
        rv["rpc_methods"]["intent.connect"]["request_params"].clone(),
    )
    .await;
    assert_eq!(intent_res.code, ResponseCode::Ok);
    let hp_res = rpc(
        &rt,
        "human.preempt",
        rv["rpc_methods"]["human.preempt"]["request_params"].clone(),
    )
    .await;
    assert_eq!(hp_res.code, ResponseCode::Ok);
    assert!(hp_res.facts["preemption_latency_us"].as_u64().unwrap() < 50_000);
}
