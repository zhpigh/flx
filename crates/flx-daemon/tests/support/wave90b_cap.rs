//! Wave 90B capacity boundary regression helper for `TunnelManager` `reuse_key` deduplication.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use flx_core::{ControlPlane, Profile, QosClass};
use flx_daemon::{DaemonRuntime, MAX_TUNNELS, TunnelManager, TunnelOpenRequest, TunnelVia};
use tokio::task::JoinSet;

/// Fill `MAX_TUNNELS - 1` slots and fire 12 concurrent opens sharing ONE `reuse_key` for the
/// final slot; asserts 1 allocated + 11 reused with zero spurious `Conflict` errors and clean
/// zero-leak shutdown.
pub async fn assert_reuse_key_storm_at_max_tunnels() {
    let rt = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(10),
    ));
    let mgr = Arc::new(TunnelManager::new());
    mgr.set_allow_loopback_for_test(true);

    for i in 0..(MAX_TUNNELS - 1) {
        let _ = mgr
            .open(
                &rt,
                TunnelOpenRequest {
                    target_host: "127.0.0.1".into(),
                    target_port: 20_000 + i as u16,
                    via: TunnelVia::Direct,
                    ttl_secs: 60,
                    owner_app: "sen".into(),
                    qos_class: QosClass::DatabaseLongLived,
                    keepalive_secs: Some(15),
                    max_idle_secs: Some(60),
                    reuse_key: None,
                    via_hops: Vec::new(),
                },
            )
            .await
            .unwrap();
    }

    let mut storm = JoinSet::new();
    for _ in 0..12 {
        let (m, r) = (Arc::clone(&mgr), rt.clone());
        storm.spawn(async move {
            m.open(
                &r,
                TunnelOpenRequest {
                    target_host: "127.0.0.1".into(),
                    target_port: 29_999,
                    via: TunnelVia::Direct,
                    ttl_secs: 60,
                    owner_app: "sen".into(),
                    qos_class: QosClass::DatabaseLongLived,
                    keepalive_secs: Some(15),
                    max_idle_secs: Some(60),
                    reuse_key: Some("sen-cap-shared".into()),
                    via_hops: Vec::new(),
                },
            )
            .await
        });
    }
    let mut ids = BTreeSet::new();
    let mut reused = 0usize;
    while let Some(res) = storm.join_next().await {
        let info = res
            .unwrap()
            .expect("shared reuse_key at MAX_TUNNELS must succeed");
        if info.reused {
            reused += 1;
        }
        ids.insert(info.tunnel_id);
    }
    assert_eq!((ids.len(), reused), (1, 11));
    assert_eq!(mgr.list().await.len(), MAX_TUNNELS);

    let closed = mgr.shutdown_all().await;
    assert_eq!(closed, MAX_TUNNELS);
    assert!(mgr.list().await.is_empty());
}
