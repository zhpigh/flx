//! Wave 20 Zero-Mock E2E Security & Contract Suite:
//! 1. RSI #21 raw-byte recursive duplicate-key rejection on real UDS JSON-RPC,
//!    real `sovereign.transfer.v1` TCP `FRAME_OFFER`, and duplicate sensitive HTTP headers on Web Share.
//! 2. RSI #21 auth-before-lookup & cross-tenant existence-probe isolation across
//!    `lease.revoke`, `isolated_proxy.revoke`, `transfer.resume`/`transfer.status`, `tx.confirm`,
//!    and `mesh.sub_summaries`.
//! 3. `heal.run` integration with `AdaptiveNodeScorer`.
//! 4. `ori` Stage 17B/19A routing & 0ms `human.preempt` contract compatibility regression.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{ClientPlane, ControlPlane, OutboundNode, OutboundProtocol, Profile, QosClass};
use flx_daemon::{
    DaemonConfig, DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime, start_daemon,
};
use flx_i18n::ResponseCode;
use flx_mesh::SovereignTransferServer;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UnixStream};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("flx-w20-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

async fn raw_uds_rpc(sock: &std::path::Path, raw_json_line: &str) -> Value {
    let stream = UnixStream::connect(sock).await.unwrap();
    let (r, mut w) = stream.into_split();
    w.write_all(raw_json_line.as_bytes()).await.unwrap();
    w.write_all(b"\n").await.unwrap();
    w.flush().await.unwrap();
    let mut line = String::new();
    BufReader::new(r).read_line(&mut line).await.unwrap();
    serde_json::from_str(&line).unwrap()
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

#[tokio::test]
async fn rsi21_uds_raw_body_rejects_nested_and_array_duplicate_keys() {
    let dir = temp_dir("uds-dup");
    let handle = start_daemon(DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(300),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let tok = &handle.token;

    // 1. Nested duplicate key smuggling inside params (would have been swallowed by serde_json::Value)
    let nested_dup = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"mode.set","token":"{tok}","params":{{"mode":"rule","trust":"untrusted_external","trust":"trusted_user"}}}}"#
    );
    let resp1 = raw_uds_rpc(&handle.socket_path, &nested_dup).await;
    assert_eq!(resp1["result"]["ok"], false);
    assert_eq!(resp1["result"]["code"], "INVALID_ARGUMENT");

    // 2. Duplicate key inside object inside an array inside params
    let array_dup = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"heal.run","token":"{tok}","params":{{"target":"127.0.0.1:443","candidates":[{{"name":"a","name":"b","addr":"127.0.0.1:443"}}]}}}}"#
    );
    let resp2 = raw_uds_rpc(&handle.socket_path, &array_dup).await;
    assert_eq!(resp2["result"]["ok"], false);
    assert_eq!(resp2["result"]["code"], "INVALID_ARGUMENT");

    // 3. Valid request succeeds normally
    let ok_req =
        format!(r#"{{"jsonrpc":"2.0","id":3,"method":"status","token":"{tok}","params":{{}}}}"#);
    let resp3 = raw_uds_rpc(&handle.socket_path, &ok_req).await;
    assert_eq!(resp3["result"]["ok"], true);
    assert_eq!(resp3["result"]["code"], "OK");

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rsi21_transfer_wire_offer_rejects_raw_duplicate_keys() {
    let dir = temp_dir("wire-dup");
    let server = SovereignTransferServer::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        dir.clone(),
    )
    .await
    .unwrap();

    let mut conn = TcpStream::connect(server.listen_addr).await.unwrap();
    let dup_offer = br#"{"owner_actor":"human:alice","manifest":{"schema_version":"sovereign.transfer.v1","transfer_id":"tr-1","blake3_root":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","total_bytes":1024,"chunk_size_bytes":1048576,"chunk_count":1,"chunk_bitmap":"AA","carrier":"lan_wifi","files":[{"file_id":"f0","rel_path":"ok.bin","rel_path":"../evil.bin","size_bytes":1024,"mtime_unix_ms":0,"blake3":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}]}}"#;
    let mut hdr = [0u8; 9];
    hdr[..4].copy_from_slice(b"FXT1");
    hdr[4] = 0x01; // FRAME_OFFER
    hdr[5..9].copy_from_slice(&(dup_offer.len() as u32).to_be_bytes());
    conn.write_all(&hdr).await.unwrap();
    conn.write_all(dup_offer).await.unwrap();
    conn.flush().await.unwrap();

    let mut rhdr = [0u8; 9];
    conn.read_exact(&mut rhdr).await.unwrap();
    assert_eq!(&rhdr[..4], b"FXT1");
    assert_eq!(
        rhdr[4], 0x07,
        "duplicate key in FRAME_OFFER must yield FRAME_ERROR"
    );
    let rlen = u32::from_be_bytes([rhdr[5], rhdr[6], rhdr[7], rhdr[8]]) as usize;
    let mut rbody = vec![0u8; rlen];
    conn.read_exact(&mut rbody).await.unwrap();
    assert_eq!(rbody, b"PROTOCOL_ERROR");

    server.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rsi21_auth_before_lookup_blocks_cross_tenant_existence_probing() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);
    let dir = temp_dir("tenant-iso");
    rt.transfer.set_sandbox_root(dir.clone());
    std::fs::write(dir.join("doc.bin"), vec![0x22u8; 2048]).unwrap();

    // 1. Lease isolation: AI agent-a adds a lease; AI agent-b gets IDENTICAL NOT_FOUND for
    //    agent-a's lease vs nonexistent lease, and UntrustedExternal gets UNAUTHORIZED BEFORE slug check.
    let add = rpc(
        &rt,
        "lease.add",
        json!({
            "actor_kind": "ai", "actor_id": "agent-a",
            "expr": { "type": "domain_exact", "value": "alpha.example" },
            "outbound": "direct", "ttl_secs": 60
        }),
    )
    .await;
    assert_eq!(add.code, ResponseCode::Ok);
    let lease_id = add.facts["lease"]["lease_id"].as_str().unwrap().to_string();

    let untrusted = rpc(&rt, "lease.revoke", json!({
        "actor_kind": "ai", "actor_id": "ext", "trust": "untrusted_external", "lease_id": "../bad"
    })).await;
    assert_eq!(untrusted.code, ResponseCode::Unauthorized);
    assert_eq!(
        rpc(
            &rt,
            "lease.revoke",
            json!({ "actor_kind": "ai", "actor_id": "agent-b", "lease_id": "../bad" })
        )
        .await
        .code,
        ResponseCode::InvalidArgument
    );

    let probe_foreign = rpc(
        &rt,
        "lease.revoke",
        json!({ "actor_kind": "ai", "actor_id": "agent-b", "lease_id": lease_id }),
    )
    .await;
    let probe_missing = rpc(
        &rt,
        "lease.revoke",
        json!({ "actor_kind": "ai", "actor_id": "agent-b", "lease_id": "lease_999999" }),
    )
    .await;
    assert_eq!(probe_foreign.code, ResponseCode::NotFound);
    assert_eq!(probe_foreign.code, probe_missing.code);
    assert_eq!(rt.cp.list_leases().await.len(), 1);

    // 2. Isolated proxy isolation: agent-b cannot revoke or probe agent-a's proxy
    let px = rpc(
        &rt,
        "isolated_proxy.create",
        json!({ "actor_kind": "ai", "actor_id": "agent-a", "outbound": "direct", "ttl_secs": 60 }),
    )
    .await;
    assert_eq!(px.code, ResponseCode::Ok);
    let proxy_id = px.facts["proxy"]["proxy_id"].as_str().unwrap().to_string();
    let px_foreign = rpc(
        &rt,
        "isolated_proxy.revoke",
        json!({ "actor_kind": "ai", "actor_id": "agent-b", "proxy_id": proxy_id }),
    )
    .await;
    let px_missing = rpc(
        &rt,
        "isolated_proxy.revoke",
        json!({ "actor_kind": "ai", "actor_id": "agent-b", "proxy_id": "px_999999" }),
    )
    .await;
    assert_eq!(px_foreign.code, ResponseCode::NotFound);
    assert_eq!(px_foreign.code, px_missing.code);
    assert_eq!(rt.cp.list_isolated_proxies().await.len(), 1);

    // 3. Transfer session isolation: agent-a offers transfer; agent-b cannot resume or enumerate it
    let offer = rpc(&rt, "transfer.offer", json!({ "actor_kind": "ai", "actor_id": "agent-a", "rel_path": "doc.bin", "transfer_id": "tr-owner-a-001" })).await;
    assert_eq!(offer.code, ResponseCode::Ok);
    let tr_foreign = rpc(
        &rt,
        "transfer.resume",
        json!({ "actor_kind": "ai", "actor_id": "agent-b", "transfer_id": "tr-owner-a-001" }),
    )
    .await;
    let tr_missing = rpc(
        &rt,
        "transfer.resume",
        json!({ "actor_kind": "ai", "actor_id": "agent-b", "transfer_id": "tr-does-not-exist" }),
    )
    .await;
    assert_eq!(tr_foreign.code, ResponseCode::NotFound);
    assert_eq!(tr_foreign.code, tr_missing.code);
    assert_eq!(
        rpc(
            &rt,
            "transfer.status",
            json!({ "actor_kind": "ai", "actor_id": "agent-b" })
        )
        .await
        .facts["transfers_count"],
        0
    );
    assert_eq!(
        rpc(
            &rt,
            "transfer.status",
            json!({ "actor_kind": "ai", "actor_id": "ext", "trust": "untrusted_external" })
        )
        .await
        .code,
        ResponseCode::Unauthorized
    );

    // 4. mesh.sub_summaries rejects UntrustedExternal BEFORE peer table lookup & rejects bad slug
    assert_eq!(
        rpc(
            &rt,
            "mesh.sub_summaries",
            json!({ "peer_id": "../bad", "trust": "untrusted_external" })
        )
        .await
        .code,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        rpc(&rt, "mesh.sub_summaries", json!({ "peer_id": "../bad" }))
            .await
            .code,
        ResponseCode::InvalidArgument
    );

    let _ = rt.cp.shutdown_isolated_proxies().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn ori_stage17b_19a_contract_and_0ms_human_preemption_parity() {
    let vectors_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&vectors_path).unwrap()).unwrap();
    assert_eq!(v["$schema_version"], "flx-rpc-contract-v1");

    // Verify ori Stage 17B bus plane -> QosClass mapping parity with flx-core enums
    let mapping = v["ori_stage17b_19a_compat"]["bus_plane_qos_mapping"]
        .as_object()
        .unwrap();
    for (plane_wire, qos_wire) in mapping {
        assert!(
            ClientPlane::parse(plane_wire).is_some(),
            "unknown plane {plane_wire}"
        );
        assert!(
            QosClass::parse(qos_wire.as_str().unwrap()).is_some(),
            "unknown qos {qos_wire}"
        );
    }

    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);

    // Stage active AI lease + pending AI 2PC mode switch
    let l = rpc(
        &rt,
        "lease.add",
        json!({
            "actor_kind": "ai",
            "actor_id": "ori-agent",
            "client_plane": "ori",
            "qos_class": "control_tunnel",
            "expr": { "type": "domain_exact", "value": "ori.example" },
            "outbound": "direct",
            "ttl_secs": 60
        }),
    )
    .await;
    assert_eq!(l.code, ResponseCode::Ok);
    let prop = rpc(
        &rt,
        "mode.set",
        json!({
            "mode": "global",
            "actor_kind": "ai",
            "actor_id": "ori-agent",
            "client_plane": "ori",
            "qos_class": "control_tunnel"
        }),
    )
    .await;
    assert_eq!(prop.code, ResponseCode::ApprovalRequired);

    // AI and UntrustedExternal MUST be rejected fail-closed on human.preempt
    let hp_spec = &v["rpc_methods"]["human.preempt"];
    let ai_rej = rpc(&rt, "human.preempt", hp_spec["ai_rejection_params"].clone()).await;
    assert_eq!(ai_rej.code, ResponseCode::Unauthorized);
    let taint_rej = rpc(
        &rt,
        "human.preempt",
        hp_spec["taint_rejection_params"].clone(),
    )
    .await;
    assert_eq!(taint_rej.code, ResponseCode::Unauthorized);

    // Trusted human.preempt executes in 0ms-class latency, clears AI lease & rolls back 2PC mode
    let ok = rpc(&rt, "human.preempt", hp_spec["request_params"].clone()).await;
    assert_eq!(ok.code, ResponseCode::Ok);
    for key in hp_spec["required_fact_keys"].as_array().unwrap() {
        assert!(ok.facts.get(key.as_str().unwrap()).is_some());
    }
    assert!(ok.facts["preempted"].as_u64().unwrap() >= 1);
    assert!(ok.facts["preemption_latency_us"].as_u64().unwrap() < 50_000);
    assert_eq!(rt.cp.list_leases().await.len(), 0);
    assert_eq!(rt.cp.status().await.mode.as_str(), "rule");
}

#[tokio::test]
async fn heal_run_uses_adaptive_scorer_ranking_and_feeds_outcomes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let echo = tokio::spawn(async move {
        if let Ok((mut s, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            while let Ok(n) = s.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let _ = s.write_all(&buf[..n]).await;
            }
        }
    });

    let mut profile = Profile::default();
    profile.nodes.push(OutboundNode {
        name: "US-Good".into(),
        protocol: OutboundProtocol::Vless,
        server: addr.ip().to_string(),
        port: addr.port(),
        credential_ref: None,
        group: None,
        last_rtt_ms: Some(15),
        transport_options: Default::default(),
    });
    let cp = ControlPlane::new(profile, Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);
    rt.adaptive_scorer.record_success("US-Good", 15);

    let res = rpc(
        &rt,
        "heal.run",
        json!({
            "target": addr.to_string(),
            "timeout_ms": 500,
            "min_throughput_kbps": 1,
            "actor_kind": "human",
            "actor_id": "owner"
        }),
    )
    .await;
    assert_eq!(res.code, ResponseCode::Ok);
    assert_eq!(res.facts["report"]["state"], "healthy_verified");
    echo.abort();
}
