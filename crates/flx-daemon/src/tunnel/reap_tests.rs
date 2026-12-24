//! Zero-mock regression test for Wave 72 P1-2:
//! Ensures `TunnelManager::commit_prepared_open` unconditionally runs `stop_and_join_entries`
//! on all reaped stale entries even when `reuse_key` conflicts and returns `Err(Conflict)`.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use flx_core::{ControlPlane, Profile, QosClass};
use flx_i18n::ResponseCode;
use tokio::net::TcpStream;

use super::*;
use crate::tunnel::guard::ValidatedTunnelTarget;

#[tokio::test]
async fn p1_2_reuse_key_conflict_unconditionally_stops_and_joins_reaped_stale_listeners() {
    let rt = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(10),
    ));
    let mgr = TunnelManager::new();
    mgr.set_allow_loopback_for_test(true);

    // 1. Open two real tunnels with real bound loopback listeners & active accept loops.
    let stale_info = mgr
        .open(
            &rt,
            TunnelOpenRequest {
                target_host: "127.0.0.1".into(),
                target_port: 19001,
                via: TunnelVia::Direct,
                ttl_secs: 60,
                owner_app: "sen".into(),
                qos_class: QosClass::Bulk,
                keepalive_secs: None,
                max_idle_secs: None,
                reuse_key: None,
                via_hops: Vec::new(),
            },
        )
        .await
        .unwrap();

    let conflict_info = mgr
        .open(
            &rt,
            TunnelOpenRequest {
                target_host: "127.0.0.1".into(),
                target_port: 19002,
                via: TunnelVia::Direct,
                ttl_secs: 60,
                owner_app: "sen".into(),
                qos_class: QosClass::Bulk,
                keepalive_secs: None,
                max_idle_secs: None,
                reuse_key: Some("rk-shared".into()),
                via_hops: Vec::new(),
            },
        )
        .await
        .unwrap();

    // Verify stale_info's listener is actively accepting connections before the race.
    assert!(TcpStream::connect(&stale_info.listen_addr).await.is_ok());

    // 2. Mark stale_info expired right before the commit lock (simulating the race between
    //    initial reap_stale() and the second write-lock acquisition in open()).
    {
        let mut guard = mgr.entries.write().await;
        let entry = guard.get_mut(&stale_info.tunnel_id).unwrap();
        entry.expires_at_ms = 1;
    }

    // 3. Call commit_prepared_open with a conflicting reuse_key specification.
    let listener = bind_loopback_listener(false).unwrap();
    let local_addr = listener.local_addr().unwrap();
    let req = TunnelOpenRequest {
        target_host: "127.0.0.1".into(),
        target_port: 19999, // conflicts with conflict_info (19002)
        via: TunnelVia::Direct,
        ttl_secs: 60,
        owner_app: "sen".into(),
        qos_class: QosClass::Bulk,
        keepalive_secs: None,
        max_idle_secs: None,
        reuse_key: Some("rk-shared".into()),
        via_hops: Vec::new(),
    };
    let err = mgr
        .commit_prepared_open(
            &rt,
            PreparedTunnelOpen {
                req,
                via_label: "direct".into(),
                hop_labels: Vec::new(),
                reuse_key: Some("rk-shared".into()),
                keepalive_secs: None,
                max_idle_secs: None,
                validated: ValidatedTunnelTarget {
                    host: "127.0.0.1".into(),
                    port: 19999,
                    dial_ip: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                    circle_peer_id: None,
                },
                validated_hops: Vec::new(),
                allow_loopback: true,
                allow_loopback_hops: false,
                enable_keepalive: false,
                listener,
                local_addr,
            },
        )
        .await
        .expect_err("mismatched reuse_key must return Conflict");
    assert_eq!(err.code, ResponseCode::Conflict);

    // 4. Stale tunnel MUST have been stopped & joined (listener closed, NOT detached/leaked),
    //    while the healthy reuse_key tunnel remains live.
    assert!(
        TcpStream::connect(&stale_info.listen_addr).await.is_err(),
        "reaped stale listener must be closed and joined even when reuse_key conflicts"
    );
    assert!(
        TcpStream::connect(&local_addr).await.is_err(),
        "unused candidate listener must be dropped on conflict"
    );
    let active = mgr.list().await;
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].tunnel_id, conflict_info.tunnel_id);

    mgr.shutdown_all().await;
}
