//! Single-master-switch `utun` anti-loop lease coordinator, `< 300ms` sleep-wake/NIC-switch
//! atomic self-heal, and crash/exit `0600` snapshot rollback (0 `unsafe`, NEVER mutates host OS).

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use flx_capture::{
    NetworkTransitionEvent, TunRoutePlan, TunRoutePlannerInput, TunSelfHealReport,
    TunSessionManager, build_macos_utun_route_plan,
};
use flx_core::{
    Actor, AdaptiveNodeScorer, PlaneContext, UTUN_SELFHEAL_SLA_MS, UtunAntiLoopPolicy,
    UtunFlowMeta, UtunLeaseSnapshot, UtunLoopDecision, cjson as json, extract_dns_upstream_ips,
    filter_routable_proxy_nodes,
};
use flx_proto::BootstrapResolver;
use serde::Serialize;

use crate::runtime::DaemonRuntime;

/// Read-only telemetry emitted after an atomic `utun` sleep-wake / NIC-switch self-heal (RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UtunSelfHealOutcome {
    pub reason: String,
    pub lease_generation: u64,
    pub dns_lease_epoch: u64,
    pub egress_iface: String,
    pub heal_duration_us: u64,
    pub heal_duration_ms: u64,
    pub within_300ms_sla: bool,
    pub anti_loop_verified: bool,
    pub proxy_bypass_count: usize,
    pub doh_dot_bypass_count: usize,
    pub local_proxy_bypass_count: usize,
    pub route_plan: TunRoutePlan,
}

#[derive(Debug)]
struct UtunInner {
    active: bool,
    lease_generation: u64,
    dns_lease_epoch: u64,
    egress_iface: String,
    gateway_v4: Option<Ipv4Addr>,
    gateway_v6: Option<Ipv6Addr>,
    policy: UtunAntiLoopPolicy,
    route_plan: TunRoutePlan,
    snapshot_path: PathBuf,
    startup_recovered: bool,
    last_heal_reason: Option<String>,
    last_heal_duration_us: u64,
    total_heals: u64,
}

impl Default for UtunInner {
    fn default() -> Self {
        let input = TunRoutePlannerInput::default();
        let route_plan = build_macos_utun_route_plan(&input, 0);
        Self {
            active: false,
            lease_generation: 0,
            dns_lease_epoch: 0,
            egress_iface: input.primary_egress_iface.unwrap_or_else(|| "en0".into()),
            gateway_v4: input.default_gateway_v4,
            gateway_v6: input.default_gateway_v6,
            policy: UtunAntiLoopPolicy::default(),
            route_plan,
            snapshot_path: std::env::temp_dir().join("flx-utun-lease-snapshot.json"),
            startup_recovered: false,
            last_heal_reason: None,
            last_heal_duration_us: 0,
            total_heals: 0,
        }
    }
}

/// Thread-safe coordinator for single-switch `utun` anti-loop guards, lease rebuilds, and rollback.
#[derive(Debug, Default)]
pub struct UtunSelfHealCoordinator {
    inner: Mutex<UtunInner>,
}

impl UtunSelfHealCoordinator {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_snapshot_path(&self, path: PathBuf) {
        if let Ok(mut st) = self.inner.lock() {
            st.snapshot_path = path;
        }
    }
    pub fn snapshot_path(&self) -> PathBuf {
        self.inner
            .lock()
            .map(|st| st.snapshot_path.clone())
            .unwrap_or_else(|_| std::env::temp_dir().join("flx-utun-lease-snapshot.json"))
    }
    pub fn classify_flow(&self, flow: &UtunFlowMeta<'_>) -> UtunLoopDecision {
        self.inner
            .lock()
            .map(|st| st.policy.classify_flow(flow))
            .unwrap_or_else(|_| UtunAntiLoopPolicy::default().classify_flow(flow))
    }
    pub fn policy_snapshot(&self) -> UtunAntiLoopPolicy {
        self.inner
            .lock()
            .map(|st| st.policy.clone())
            .unwrap_or_default()
    }
    pub fn route_plan(&self) -> TunRoutePlan {
        self.inner
            .lock()
            .map(|st| st.route_plan.clone())
            .unwrap_or_else(|_| build_macos_utun_route_plan(&TunRoutePlannerInput::default(), 0))
    }

    pub fn snapshot(&self) -> UtunLeaseSnapshot {
        let st = self.inner.lock().expect("utun mutex poisoned");
        UtunLeaseSnapshot {
            active: st.active,
            lease_generation: st.lease_generation,
            dns_lease_epoch: st.dns_lease_epoch,
            egress_iface: st.egress_iface.clone(),
            gateway_v4: st.gateway_v4,
            gateway_v6: st.gateway_v6,
            local_proxy_exempt_count: st.policy.local_proxy_addrs.len(),
            upstream_node_exempt_count: st.policy.upstream_node_ips.len(),
            doh_dot_exempt_count: st.policy.doh_dot_resolver_ips.len(),
            last_heal_reason: st.last_heal_reason.clone(),
            last_heal_duration_us: st.last_heal_duration_us,
            total_heals: st.total_heals,
            startup_recovered: st.startup_recovered,
            snapshot_present: flx_core::config::path_exists_nofollow(&st.snapshot_path),
        }
    }

    pub async fn activate_single_switch(
        &self,
        rt: &DaemonRuntime,
        iface: Option<&str>,
        gw_v4: Option<Ipv4Addr>,
        gw_v6: Option<Ipv6Addr>,
    ) -> io::Result<UtunLeaseSnapshot> {
        let (out, snap) = self
            .apply_lease_update(rt, "activate", iface, gw_v4, gw_v6, true)
            .await;
        if !out.anti_loop_verified {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "anti-loop failed",
            ));
        }
        if let Some((path, payload)) = snap {
            write_lease_snapshot(&path, &payload)?;
        }
        Ok(self.snapshot())
    }

    /// Atomically rebuild route & DNS leases + anti-loop guards after sleep-wake or NIC switch.
    pub async fn rebuild_on_wake_or_switch(
        &self,
        rt: &DaemonRuntime,
        reason: &str,
        new_iface: Option<&str>,
        gw_v4: Option<Ipv4Addr>,
        gw_v6: Option<Ipv6Addr>,
    ) -> UtunSelfHealOutcome {
        let (out, snap) = self
            .apply_lease_update(rt, reason, new_iface, gw_v4, gw_v6, false)
            .await;
        if let Some((path, payload)) = snap {
            let _ = write_lease_snapshot(&path, &payload);
        }
        out
    }

    async fn apply_lease_update(
        &self,
        rt: &DaemonRuntime,
        reason: &str,
        iface: Option<&str>,
        gw_v4: Option<Ipv4Addr>,
        gw_v6: Option<Ipv6Addr>,
        activating: bool,
    ) -> (UtunSelfHealOutcome, Option<(PathBuf, serde_json::Value)>) {
        let started = Instant::now();
        let (local_proxy_addrs, proxy_ips, doh_dot_ips, uds_paths) = collect_exemptions(rt).await;
        let state_ver = rt.state_version().await;
        let mut st = self.inner.lock().expect("utun mutex poisoned");
        if let Some(raw) = iface {
            st.egress_iface = sanitize_iface(Some(raw), &st.egress_iface);
        }
        if gw_v4.is_some() {
            st.gateway_v4 = gw_v4;
        }
        if gw_v6.is_some() {
            st.gateway_v6 = gw_v6;
        }
        st.lease_generation = st.lease_generation.saturating_add(1);
        st.dns_lease_epoch = st.dns_lease_epoch.saturating_add(1);
        st.policy.refresh(
            local_proxy_addrs,
            proxy_ips.clone(),
            doh_dot_ips.clone(),
            uds_paths,
        );
        let plan_ver = if activating {
            st.lease_generation
        } else {
            state_ver.max(st.lease_generation)
        };
        let plan = build_macos_utun_route_plan(
            &TunRoutePlannerInput {
                primary_egress_iface: Some(st.egress_iface.clone()),
                default_gateway_v4: st.gateway_v4,
                default_gateway_v6: st.gateway_v6,
                proxy_server_ips: proxy_ips.clone(),
                control_plane_ips: doh_dot_ips.clone(),
                ..TunRoutePlannerInput::default()
            },
            plan_ver,
        );
        let anti_loop_verified = plan.verify_no_loop(&proxy_ips).is_ok()
            && doh_dot_ips
                .iter()
                .all(|&ip| plan.is_ip_bypassed(ip).is_some());
        if activating && anti_loop_verified {
            st.active = true;
        }
        st.route_plan = plan.clone();
        let heal_duration_us = started.elapsed().as_micros() as u64;
        let heal_duration_ms = heal_duration_us / 1000;
        if !activating {
            st.last_heal_reason = Some(reason.to_string());
            st.last_heal_duration_us = heal_duration_us;
            st.total_heals = st.total_heals.saturating_add(1);
        }
        let maybe_snap = st.active.then(|| {
            let body = json!({
                "active": true,
                "lease_generation": st.lease_generation,
                "dns_lease_epoch": st.dns_lease_epoch,
                "egress_iface": st.egress_iface,
            });
            (st.snapshot_path.clone(), body)
        });
        let out = UtunSelfHealOutcome {
            reason: reason.to_string(),
            lease_generation: st.lease_generation,
            dns_lease_epoch: st.dns_lease_epoch,
            egress_iface: st.egress_iface.clone(),
            heal_duration_us,
            heal_duration_ms,
            within_300ms_sla: heal_duration_ms < UTUN_SELFHEAL_SLA_MS,
            anti_loop_verified,
            proxy_bypass_count: st.policy.upstream_node_ips.len(),
            doh_dot_bypass_count: st.policy.doh_dot_resolver_ips.len(),
            local_proxy_bypass_count: st.policy.local_proxy_addrs.len(),
            route_plan: plan,
        };
        (out, maybe_snap)
    }

    /// Synchronize a `flx_capture::TunSessionManager` with current anti-loop exemptions & self-heal.
    pub fn sync_session_manager(
        &self,
        mgr: &mut TunSessionManager,
        event: NetworkTransitionEvent,
        scorer: &AdaptiveNodeScorer,
        now_ms: u64,
        stale_ttl_ms: u64,
    ) -> TunSelfHealReport {
        let policy = self.policy_snapshot();
        mgr.route_input.control_plane_ips = policy.doh_dot_resolver_ips;
        for addr in policy.local_proxy_addrs {
            mgr.engine.loop_guard.protect_endpoint(addr);
        }
        mgr.on_sleep_wake_or_interface_change(event, scorer, now_ms, stale_ttl_ms)
    }

    /// Atomically roll back in-memory `utun` lease and remove `0600` snapshot file (zero residual).
    pub fn rollback(&self) -> io::Result<bool> {
        let (was_active, path) = {
            let mut st = self
                .inner
                .lock()
                .map_err(|_| io::Error::other("utun state mutex poisoned"))?;
            let was = st.active;
            st.active = false;
            (was, st.snapshot_path.clone())
        };
        Ok(was_active | remove_snapshot_nofollow(&path)?)
    }

    /// Detect and atomically clean any leftover `0600` `utun` lease snapshot after an unclean crash.
    pub fn recover_stale_snapshot(&self) -> io::Result<bool> {
        let path = self.snapshot_path();
        if !remove_snapshot_nofollow(&path)? {
            return Ok(false);
        }
        if let Ok(mut st) = self.inner.lock() {
            st.active = false;
            st.startup_recovered = true;
        }
        Ok(true)
    }
}

impl DaemonRuntime {
    pub(crate) async fn audit_startup_utun_recovery(&self) {
        if let Ok(true) = self.utun.recover_stale_snapshot() {
            let detail = format!(
                "recovered=true,snapshot={}",
                self.utun.snapshot_path().display()
            );
            let _ = self
                .cp
                .record_audited_mutation(
                    &Actor::Human("system".into()),
                    "utun_crash_recovered",
                    "recovered leftover utun lease snapshot on startup",
                    detail,
                    &PlaneContext::default(),
                )
                .await;
        }
    }
}

async fn collect_exemptions(
    rt: &DaemonRuntime,
) -> (Vec<SocketAddr>, Vec<IpAddr>, Vec<IpAddr>, Vec<String>) {
    let nodes = rt.list_nodes().await;
    let resolver = BootstrapResolver::global();
    let mut proxy_ips = Vec::new();
    for node in filter_routable_proxy_nodes(&nodes) {
        if let Ok(ip) = node.server.parse::<IpAddr>() {
            proxy_ips.push(ip);
        } else if let Some(ip) = resolver.preferred_ip(&node.server) {
            proxy_ips.push(ip);
        }
    }
    let local = rt
        .mixed
        .read()
        .await
        .as_ref()
        .map(|h| vec![h.listen_addr])
        .unwrap_or_default();
    let uds = rt
        .uds_socket_path()
        .map(|p| vec![p.display().to_string()])
        .unwrap_or_default();
    (
        local,
        proxy_ips,
        extract_dns_upstream_ips(rt.dns.config()),
        uds,
    )
}

fn write_lease_snapshot(path: &std::path::Path, payload: &serde_json::Value) -> io::Result<()> {
    let bytes = flx_core::to_compact_json_vec(payload)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    flx_core::config::persistence::write_atomic_file_no_backup(path, &bytes)
        .map_err(|e| io::Error::other(e.to_string()))
}

fn remove_snapshot_nofollow(path: &std::path::Path) -> io::Result<bool> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "symlink"));
    }
    std::fs::remove_file(path)?;
    Ok(true)
}

fn sanitize_iface(raw: Option<&str>, fallback: &str) -> String {
    match raw.map(str::trim) {
        Some(s)
            if !s.is_empty()
                && s.len() <= 16
                && s.as_bytes()[0].is_ascii_alphabetic()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')) =>
        {
            s.to_string()
        }
        _ => fallback.to_string(),
    }
}
