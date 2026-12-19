//! GeoIP/GeoSite silent bootstrap, one-click hot-reload, and periodic auto-update engine.
//!
//! Uses hardened `http_fetch::fetch_bytes_hardened` (`curl -q -g --noproxy * -K -` + SSRF +
//! `BootstrapResolver` + `MAX_GEO_PACK_BYTES` 8 MiB OOM bomb guard), verifies SHA-256 in
//! constant time, atomically persists via RSI #27 `.tmp.<pid>.<atomic_seq>` + `sync_all` +
//! `rename`, hot-swaps the active `GeoPackSnapshot` into `ControlPlane` + `MixedInbound`, and
//! degrades gracefully to the existing/built-in pack on any upstream error without ever blocking.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::routing::{
    GeoAutoUpdateConfig, GeoAutoUpdatePolicy, GeoAutoUpdateReport, GeoUpdateOutcome,
    MAX_GEO_PACK_BYTES,
};
use flx_proto::BootstrapResolver;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::http_fetch::fetch_bytes_hardened;
use crate::runtime::DaemonRuntime;

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Perform a single silent bootstrap or periodic/manual GeoIP/GeoSite hot-reload cycle.
///
/// On ANY error (SSRF blocked, DNS/HTTP failure, corrupted SHA-256, OOM cap exceeded, invalid JSON),
/// preserves the currently active snapshot (built-in or previously persisted disk pack) and returns
/// `GeoUpdateOutcome::DegradedToExisting` so live proxy traffic is NEVER disrupted.
#[allow(clippy::too_many_arguments)]
pub async fn bootstrap_or_update_geo_pack(
    rt: &DaemonRuntime,
    url: &str,
    expected_sha256: Option<&str>,
    force: bool,
    interval_secs: u64,
    timeout_secs: u64,
    resolver: &BootstrapResolver,
) -> GeoAutoUpdateReport {
    let now = unix_now_secs();
    let current = rt.wave18.geo_pack.snapshot();
    if !GeoAutoUpdatePolicy::should_fetch(&current, now, interval_secs, force) {
        return GeoAutoUpdatePolicy::build_report(GeoUpdateOutcome::UpToDate, &current, now, None);
    }

    let max_bytes = usize::try_from(MAX_GEO_PACK_BYTES).unwrap_or(8 * 1024 * 1024);
    let fetched = match fetch_bytes_hardened(
        url,
        max_bytes,
        timeout_secs,
        rt.allow_loopback_sub_fetch(),
        resolver,
    )
    .await
    {
        Ok(res) => res,
        Err(err) => {
            return GeoAutoUpdatePolicy::build_report(
                GeoUpdateOutcome::DegradedToExisting,
                &current,
                now,
                err.diagnostic.or_else(|| Some(format!("{:?}", err.code))),
            );
        }
    };

    let old_ruleset = rt.current_ruleset().await;
    match rt
        .wave18
        .geo_pack
        .hot_reload_from_bytes(&fetched.body, expected_sha256, true)
    {
        Ok(_) => {
            let next = rt.wave18.geo_pack.snapshot();
            rt.cp.set_geo_pack(next.clone()).await;
            let _ = rt.reconcile_selective_disconnect(&old_ruleset).await;
            let _ = rt.reconcile_mixed_routing().await;
            GeoAutoUpdatePolicy::build_report(GeoUpdateOutcome::HotReloaded, &next, now, None)
        }
        Err(err) => GeoAutoUpdatePolicy::build_report(
            GeoUpdateOutcome::DegradedToExisting,
            &current,
            now,
            Some(err.to_string()),
        ),
    }
}

/// Spawn a non-blocking background task that silently bootstraps the GeoIP/GeoSite pack on start
/// (if missing/built-in) and periodically refreshes it on `cfg.clamped_interval_secs()` until
/// `shutdown_rx` signals exit. Never blocks daemon cold-start or proxy forwarding.
pub fn spawn_geo_auto_update_loop(
    rt: DaemonRuntime,
    cfg: GeoAutoUpdateConfig,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Option<JoinHandle<()>> {
    if !cfg.enabled {
        return None;
    }
    let url = cfg.pack_url.clone()?.trim().to_string();
    if url.is_empty() {
        return None;
    }
    let expected_sha = cfg.expected_sha256.clone();
    let interval_secs = cfg.clamped_interval_secs();
    let timeout_secs = cfg.clamped_timeout_secs();

    Some(flx_core::spawn_boxed(async move {
        let resolver = BootstrapResolver::global();
        // Initial non-blocking silent bootstrap when local pack is missing or stale.
        let _ = bootstrap_or_update_geo_pack(
            &rt,
            &url,
            expected_sha.as_deref(),
            false,
            interval_secs,
            timeout_secs,
            &resolver,
        )
        .await;

        let period = Duration::from_secs(interval_secs);
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                _ = tokio::time::sleep(period) => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                    let _ = bootstrap_or_update_geo_pack(
                        &rt,
                        &url,
                        expected_sha.as_deref(),
                        false,
                        interval_secs,
                        timeout_secs,
                        &resolver,
                    )
                    .await;
                }
            }
        }
    }))
}
