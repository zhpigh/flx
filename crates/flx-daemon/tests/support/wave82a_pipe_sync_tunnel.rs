//! Wave 82A concurrent stress runners for `sync.*` and `tunnel.*` L1 pipes.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_daemon::link_core::{
    LinkCoreClient, SyncAckParams, SyncRecvParams, SyncSendParams, TunnelOpenParams, close_tunnel,
    list_tunnels, open_tunnel_with, sync_ack, sync_recv, sync_send,
};
use flx_daemon::{DaemonClient, DaemonHandle, decode_strict_base64, encode_standard_base64};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinSet;

use super::support::{HopTelemetry, auth_sync_mac, ingest_sync, mk_sync_env};

pub async fn stress_sync_pipe(
    h: &DaemonHandle,
    client: &DaemonClient,
    link: &LinkCoreClient,
) -> usize {
    let mut tasks = JoinSet::new();
    for (circle, target, tag) in [
        ("circle-alpha", "peer-a1", "alpha"),
        ("circle-beta", "peer-b1", "beta"),
    ] {
        for i in 0..8usize {
            let l = link.clone();
            let raw: Vec<u8> = (0..128usize)
                .map(|j| ((i * 29 + j * 7 + if tag == "alpha" { 0xA1 } else { 0xB2 }) & 0xFF) as u8)
                .collect();
            let b64 = encode_standard_base64(&raw);
            let (c, t, mid) = (
                circle.to_string(),
                target.to_string(),
                format!("{tag}-msg-{i}"),
            );
            tasks.spawn(async move {
                let r = sync_send(
                    &l,
                    &SyncSendParams {
                        topic: "emo.people.v1".into(),
                        circle_id: Some(c),
                        target_peer_id: Some(t),
                        msg_id: mid,
                        ciphertext_b64: b64,
                        ttl_sec: Some(300),
                        require_online: Some(true),
                    },
                )
                .await;
                assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
            });
        }
    }
    while let Some(res) = tasks.join_next().await {
        res.unwrap();
    }

    // Cross-circle send MUST be rejected Unauthorized.
    assert_eq!(
        sync_send(
            link,
            &SyncSendParams {
                topic: "emo.people.v1".into(),
                circle_id: Some("circle-alpha".into()),
                target_peer_id: Some("peer-b1".into()),
                msg_id: "cross-send-deny".into(),
                ciphertext_b64: encode_standard_base64(b"cross-secret"),
                ..Default::default()
            },
        )
        .await
        .code,
        ResponseCode::Unauthorized
    );

    // Loopback outbox -> authenticate with own circle MAC -> ingest -> verify 0 cross-circle leak.
    for (circle, sender, wrong_circle, prefix) in [
        ("circle-alpha", "peer-a1", "circle-beta", "alpha-msg-"),
        ("circle-beta", "peer-b1", "circle-alpha", "beta-msg-"),
    ] {
        let out = h
            .runtime
            .sync_pipe
            .take_outbox_packets(circle, "emo.people.v1")
            .await;
        assert_eq!(out.len(), 8);
        let mut forged = mk_sync_env(
            circle,
            "emo.people.v1",
            sender,
            &format!("{prefix}forged"),
            out[0].epoch,
            out[0].ciphertext.as_b64_str(),
        );
        forged.circle_mac = Some(auth_sync_mac(h, wrong_circle, &forged).await);
        assert_eq!(
            ingest_sync(h, forged).await,
            Err(ResponseCode::Unauthorized)
        );

        for pkt in &out {
            let mut env = mk_sync_env(
                circle,
                &pkt.topic,
                sender,
                &pkt.msg_id,
                pkt.epoch,
                pkt.ciphertext.as_b64_str(),
            );
            env.wire_seq = Some(pkt.wire_seq);
            env.circle_mac = Some(auth_sync_mac(h, circle, &env).await);
            assert!(ingest_sync(h, env).await.is_ok());
        }
        let rec = sync_recv(
            link,
            &SyncRecvParams {
                topic: "emo.people.v1".into(),
                circle_id: Some(circle.into()),
                limit: Some(32),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            (rec.code, &rec.facts["count"]),
            (ResponseCode::Ok, &json!(8))
        );
        let mut seen = BTreeSet::new();
        for env in rec.facts["envelopes"].as_array().unwrap() {
            let mid = env["msg_id"].as_str().unwrap();
            assert!(
                mid.starts_with(prefix),
                "cross-circle leak: {mid} in {circle}"
            );
            let raw = decode_strict_base64(env["ciphertext_b64"].as_str().unwrap()).unwrap();
            assert_eq!(raw.len(), 128);
            seen.insert(mid.to_string());
        }
        assert_eq!(seen.len(), 8);
        let up_to = rec.facts["next_cursor"].as_u64().unwrap();
        let ack = sync_ack(
            link,
            &SyncAckParams {
                topic: "emo.people.v1".into(),
                circle_id: Some(circle.into()),
                up_to_seq: Some(up_to),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            (ack.code, ack.facts["remaining_inbox"].as_u64()),
            (ResponseCode::Ok, Some(0))
        );
        assert_eq!(
            client
                .call("sync.status", json!({ "circle_id": circle }))
                .await
                .code,
            ResponseCode::Ok
        );
    }

    // Revoke peer-a2 -> immediate fail-closed Unauthorized on send & ingest.
    let new_epoch = h.runtime.sync_pipe.revoke_peer("peer-a2").await;
    assert!(new_epoch >= 2);
    assert_eq!(
        sync_send(
            link,
            &SyncSendParams {
                topic: "emo.people.v1".into(),
                circle_id: Some("circle-alpha".into()),
                target_peer_id: Some("peer-a2".into()),
                msg_id: "revoked-send".into(),
                ciphertext_b64: encode_standard_base64(b"blocked"),
                ..Default::default()
            },
        )
        .await
        .code,
        ResponseCode::Unauthorized
    );
    let mut rev_env = mk_sync_env(
        "circle-alpha",
        "emo.people.v1",
        "peer-a2",
        "revoked-in",
        new_epoch,
        &encode_standard_base64(b"blocked"),
    );
    rev_env.circle_mac = Some(auth_sync_mac(h, "circle-alpha", &rev_env).await);
    assert_eq!(
        ingest_sync(h, rev_env).await,
        Err(ResponseCode::Unauthorized)
    );
    16
}

pub async fn stress_tunnel_pipe(
    link: &LinkCoreClient,
    echo_addr: SocketAddr,
    socks_hop: &HopTelemetry,
    http_hop: &HopTelemetry,
) -> (usize, usize) {
    let req = TunnelOpenParams {
        target_host: "127.0.0.1".into(),
        target_port: echo_addr.port(),
        via: Some("direct".into()),
        ttl_secs: Some(300),
        owner_app: Some("sen".into()),
        qos_class: Some("database_long_lived".into()),
        keepalive_secs: Some(15),
        max_idle_secs: Some(30),
        reuse_key: Some("w82a-db-chain".into()),
        via_hops: vec![
            format!("socks5://localhost:{}", socks_hop.addr.port()),
            format!("http://[::1]:{}", http_hop.addr.port()),
        ],
    };

    // Concurrent open_tunnel_with storm on identical reuse_key -> 1 tunnel, 5 reused.
    let mut opens = JoinSet::new();
    for _ in 0..6 {
        let (l, r) = (link.clone(), req.clone());
        opens.spawn(async move { open_tunnel_with(&l, &r).await });
    }
    let mut ids = BTreeSet::new();
    let mut reused_hits = 0usize;
    let mut listen_addr = String::new();
    while let Some(res) = opens.join_next().await {
        let env = res.unwrap();
        assert_eq!(env.code, ResponseCode::Ok, "{env:?}");
        if env.facts["reused"] == json!(true) {
            reused_hits += 1;
        }
        listen_addr = env.facts["listen_addr"].as_str().unwrap().to_string();
        ids.insert(env.facts["tunnel_id"].as_str().unwrap().to_string());
    }
    assert_eq!((ids.len(), reused_hits), (1, 5));
    let chain_id = ids.into_iter().next().unwrap();

    // 8 concurrent binary echo streams through SOCKS5 -> HTTP CONNECT -> Echo.
    let mut conns = JoinSet::new();
    for cid in 0..8usize {
        let addr = listen_addr.clone();
        conns.spawn(async move {
            let mut s = TcpStream::connect(&addr).await.unwrap();
            let payload: Vec<u8> = (0..4096usize)
                .map(|i| ((cid * 41 + i * 17) & 0xFF) as u8)
                .collect();
            s.write_all(&payload).await.unwrap();
            let mut echoed = vec![0u8; payload.len()];
            s.read_exact(&mut echoed).await.unwrap();
            assert_eq!(echoed, payload);
        });
    }
    while let Some(res) = conns.join_next().await {
        res.unwrap();
    }
    assert!(socks_hop.hits.load(Ordering::Relaxed) >= 8);
    assert!(http_hop.hits.load(Ordering::Relaxed) >= 8);

    // Idle-reap tunnel (max_idle_secs=1) over HTTP CONNECT hop -> auto-reaped after idle.
    let idle_open = open_tunnel_with(
        link,
        &TunnelOpenParams {
            target_host: "127.0.0.1".into(),
            target_port: echo_addr.port(),
            via: Some("direct".into()),
            ttl_secs: Some(300),
            owner_app: Some("sen".into()),
            qos_class: Some("database_long_lived".into()),
            max_idle_secs: Some(1),
            reuse_key: Some("w82a-db-idle".into()),
            via_hops: vec![format!("http://[::1]:{}", http_hop.addr.port())],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(idle_open.code, ResponseCode::Ok, "{idle_open:?}");
    let idle_listen = idle_open.facts["listen_addr"].as_str().unwrap().to_string();
    {
        let mut s = TcpStream::connect(&idle_listen).await.unwrap();
        s.write_all(b"idle-probe-ok").await.unwrap();
        let mut got = [0u8; 13];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"idle-probe-ok");
    }
    tokio::time::sleep(Duration::from_millis(1350)).await;
    let listed = list_tunnels(link).await;
    assert_eq!(listed.code, ResponseCode::Ok);
    assert!(listed.facts["idle_reaped"].as_u64().unwrap() >= 1);
    assert!(TcpStream::connect(&idle_listen).await.is_err());

    assert_eq!(close_tunnel(link, &chain_id).await.code, ResponseCode::Ok);
    assert!(TcpStream::connect(&listen_addr).await.is_err());
    assert_eq!(list_tunnels(link).await.facts["count"], json!(0));
    (reused_hits, 8)
}
