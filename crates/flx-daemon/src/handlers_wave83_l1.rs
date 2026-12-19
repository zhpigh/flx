//! Wave 83A `flx.sock` L1 multi-tunnel real-time observability (`l1.observability`) and
//! graceful atomic rollback stop (`daemon.stop`) RPC handlers.
//!
//! Security & hygiene invariants:
//! - `0600` UDS capability token auth + strict `deny_unknown` + fail-closed `untrusted_external`.
//! - `l1.observability` is strictly read-only and redacted (zero raw hosts, URLs, tokens, paths, or ciphertext).
//! - `daemon.stop` is strictly Human-only, atomically rolls back sysproxy + DNS before signalling shutdown.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use flx_capture::ProxySnapshotFile;
use flx_core::cjson as json;
use flx_core::{JsonObj, VecMap};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde::Serialize;
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_strict_human_ctx};
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::runtime::DaemonRuntime;
use crate::stream_pipe::{StreamStatusQuery, StreamStatusResult};
use crate::sync_pipe::rpc_parse::validate_actor_kind;
use crate::transfer_pipe::TransferListFilter;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];
const STOP_KEYS: &[&str] = &["reason"];

#[derive(Debug, Default, Serialize)]
struct QosTunnelBucket {
    tunnel_count: usize,
    active_conns: u64,
    bytes_tx: u64,
    bytes_rx: u64,
}

#[derive(Debug, Serialize)]
struct ReuseKeyTunnelBucket {
    tunnel_count: usize,
    reused: bool,
    qos_class: &'static str,
    active_conns: u64,
    bytes_tx: u64,
    bytes_rx: u64,
}

/// Dispatch Wave 83A `l1.observability` and `daemon.stop` RPC methods.
pub(crate) fn try_route_wave83_l1_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "l1.observability" => Some(Box::pin(handle_l1_observability(rt, cat, loc, p))),
        "daemon.stop" => Some(Box::pin(handle_daemon_stop(rt, cat, loc, p))),
        _ => crate::handlers_wave84_capture::try_route_wave84_capture_rpc(rt, cat, loc, method, p),
    }
}

async fn handle_l1_observability(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "l1.observability";
    if let Err(err) = validate_actor_kind(p) {
        return err_env(cat, loc, STEP, err);
    }
    if let Some(env) = check_trusted_read(rt, cat, loc, STEP, p).await {
        return env;
    }
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }

    let status = rt.cp_status().await;
    let sv = status.state_version;
    let tunnels = rt.tunnels.list().await;
    let idle_reaped = rt.tunnels.idle_reaped_count();

    let mut total_tunnel_conns: u64 = 0;
    let mut total_tunnel_tx: u64 = 0;
    let mut total_tunnel_rx: u64 = 0;
    let mut by_qos: VecMap<&'static str, QosTunnelBucket> = VecMap::new();
    let mut by_reuse: VecMap<String, ReuseKeyTunnelBucket> = VecMap::new();

    for t in &tunnels {
        total_tunnel_conns = total_tunnel_conns.saturating_add(t.active_conns);
        total_tunnel_tx = total_tunnel_tx.saturating_add(t.bytes_tx);
        total_tunnel_rx = total_tunnel_rx.saturating_add(t.bytes_rx);

        let qos_key = t.qos_class.as_str();
        let q = by_qos.entry(qos_key).or_default();
        q.tunnel_count += 1;
        q.active_conns = q.active_conns.saturating_add(t.active_conns);
        q.bytes_tx = q.bytes_tx.saturating_add(t.bytes_tx);
        q.bytes_rx = q.bytes_rx.saturating_add(t.bytes_rx);

        if let Some(ref rk) = t.reuse_key {
            if let Some(b) = by_reuse.get_mut(rk) {
                b.tunnel_count += 1;
                b.reused |= t.reused;
                b.active_conns = b.active_conns.saturating_add(t.active_conns);
                b.bytes_tx = b.bytes_tx.saturating_add(t.bytes_tx);
                b.bytes_rx = b.bytes_rx.saturating_add(t.bytes_rx);
            } else {
                by_reuse.insert(
                    rk.clone(),
                    ReuseKeyTunnelBucket {
                        tunnel_count: 1,
                        reused: t.reused,
                        qos_class: qos_key,
                        active_conns: t.active_conns,
                        bytes_tx: t.bytes_tx,
                        bytes_rx: t.bytes_rx,
                    },
                );
            }
        }
    }

    let conn_stats = rt.conn_tracker.stats();
    let mixed_stats = rt.traffic_stats().await;
    let total_active_conns = conn_stats
        .active_count
        .max(mixed_stats.active_connections as usize);
    let total_upload_bytes = conn_stats
        .total_upload_bytes
        .max(mixed_stats.total_up_bytes);
    let total_download_bytes = conn_stats
        .total_download_bytes
        .max(mixed_stats.total_down_bytes);

    let sync_snap = {
        let circles = rt.wave31.circles.read().await;
        rt.sync_pipe.status(&circles, None, None).await
    };
    let stream_active = match rt
        .stream_pipe
        .status(
            None,
            StreamStatusQuery {
                stream_id: None,
                circle_id: None,
                limit: 1,
            },
        )
        .await
    {
        Ok(StreamStatusResult::Global(g)) => g.active_streams,
        _ => 0,
    };
    let transfer_active = rt
        .transfer_pipe
        .list(
            None,
            TransferListFilter {
                state_label: "all".to_string(),
                state: None,
                circle_id: None,
                limit: 1,
            },
        )
        .await
        .active_count;

    let _ = rt.dns.purge_expired_cache();
    let dns_stats = rt.dns.stats();
    let dns_wd = rt.dns.watchdog_snapshot();
    let poison_blocked = dns_stats
        .poison_blocked
        .saturating_add(dns_wd.total_poisoned_detected)
        .saturating_add(dns_wd.total_fake_ip_loopbacks);

    let fo_snap = rt.failover.status_snapshot(None);
    let active_node = status.selected_outbound;
    let strict_hold = fo_snap
        .groups
        .iter()
        .find(|g| g.active_outbound.as_deref() == Some(active_node.as_str()))
        .map(|g| g.strict_hold)
        .unwrap_or_else(|| fo_snap.groups.iter().any(|g| g.strict_hold));

    let managed_active = rt
        .sysproxy
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| m.is_active()))
        .unwrap_or(false);
    let snapshot_present = ProxySnapshotFile::new(rt.sysproxy_snapshot_path())
        .load()
        .ok()
        .flatten()
        .is_some();

    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "mode": status.mode.as_str(),
            "tunnels": json!({
                "active_count": tunnels.len(),
                "idle_reaped": idle_reaped,
                "total_active_conns": total_tunnel_conns,
                "total_bytes_tx": total_tunnel_tx,
                "total_bytes_rx": total_tunnel_rx,
                "by_qos_class": by_qos,
                "by_reuse_key": by_reuse,
            }),
            "connections": json!({
                "active_count": total_active_conns,
                "total_opened": conn_stats.total_opened,
                "total_closed": conn_stats.total_closed,
                "total_upload_bytes": total_upload_bytes,
                "total_download_bytes": total_download_bytes,
                "up_bps": mixed_stats.up_bps,
                "down_bps": mixed_stats.down_bps,
            }),
            "pipes": json!({
                "sync_topics": sync_snap.topic_count,
                "sync_outbox": sync_snap.total_outbox,
                "sync_inbox": sync_snap.total_inbox,
                "stream_active": stream_active,
                "transfer_active": transfer_active,
            }),
            "dns": json!({
                "cache_entries": dns_stats.cache_entries,
                "cache_capacity": dns_stats.cache_capacity,
                "cache_hits": dns_stats.cache_hits,
                "cache_misses": dns_stats.cache_misses,
                "cache_flushes": dns_stats.cache_flushes,
                "poison_blocked": poison_blocked,
                "fake_ip_entries": dns_stats.fake_ip_entries,
                "china_direct_queries": dns_stats.china_direct_queries,
                "overseas_queries": dns_stats.overseas_queries,
            }),
            "failover": json!({
                "active_node": active_node,
                "failover_count": fo_snap.total_switches,
                "suppressed_flaps": fo_snap.suppressed_flaps,
                "pool_exhausted_count": fo_snap.pool_exhausted_count,
                "strict_hold": strict_hold,
            }),
            "sysproxy": json!({
                "managed_active": managed_active,
                "snapshot_present": snapshot_present,
                "startup_recovered": rt.sysproxy_startup_recovered(),
            }),
            "utun": rt.utun.snapshot(),
        }),
    )
}

async fn handle_daemon_stop(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "daemon.stop";
    if let Err(err) =
        JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(STOP_KEYS, RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("daemon stop");
    let (actor, ctx) = match parse_strict_human_ctx(
        rt,
        cat,
        loc,
        p,
        (STEP, reason),
        "untrusted_external cannot stop daemon",
        "daemon.stop is strictly human-only; AI actors are forbidden",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };

    let utun_rolled_back = rt.utun.rollback().unwrap_or(false);
    let sysproxy_restored = rt.restore_sysproxy().unwrap_or(false);
    let dns_cache_flushed = rt.dns.flush_cache();
    let snapshot_present = ProxySnapshotFile::new(rt.sysproxy_snapshot_path())
        .load()
        .ok()
        .flatten()
        .is_some();

    let sv = match rt
        .audit_mutation(
            &actor,
            "daemon_stop",
            reason,
            format!(
                "utun_rolled_back={utun_rolled_back},sysproxy_restored={sysproxy_restored},dns_flushed={dns_cache_flushed},snapshot_present={snapshot_present}"
            ),
            &ctx,
        )
        .await
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let rt_stop = rt.clone();
    flx_core::spawn_boxed(async move {
        tokio::time::sleep(Duration::from_millis(15)).await;
        let _ = rt_stop.trigger_graceful_shutdown();
    });

    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "stopping": true,
            "utun_rolled_back": utun_rolled_back,
            "sysproxy_restored": sysproxy_restored,
            "dns_cache_flushed": dns_cache_flushed,
            "snapshot_present": snapshot_present,
        }),
    )
}
