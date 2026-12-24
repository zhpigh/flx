use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock as StdRwLock};
use std::time::{Duration, Instant};

use flx_i18n::{LocaleCatalog, MessageKey, ResponseCode, params};
use tokio::sync::{RwLock, watch};

use crate::config::{
    EffectiveTheme, OutboundNode, Profile, RoutingMode, ThemeMode, is_reserved_outbound_name,
};
use crate::dns::FakeIpPool;
use crate::isolated_proxy::IsolatedProxyManager;
use crate::outbound::{DialerRegistry, Outbound};
use crate::routing::{GeoPackSnapshot, RouteRule, RoutingEngine};
use crate::safety::state::{
    ControlPlaneState, build_routing_engine, bump_version, persist_profile_candidate,
    prune_expired_leases, record_audit, unix_now_ms,
};
use crate::safety::{
    Actor, AntiSelfLockoutPins, GuardrailError, PendingTransaction, Snapshot, StatusView,
};

/// Compiled routing snapshot used by `flx-capture` and `flx-daemon` to evaluate traffic
/// and perform selective connection invalidation when state changes.
#[derive(Debug, Clone)]
pub struct RoutingSnapshot {
    pub state_version: u64,
    pub mode: RoutingMode,
    pub selected_outbound: String,
    pub nodes: Vec<OutboundNode>,
    pub engine: RoutingEngine,
    pub fake_ip: bool,
    pub sniffing: bool,
    pub kill_switch: bool,
}

/// Result of proposing a high-impact change (committed immediately for Human, 2PC pending for AI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeOutcome {
    Committed {
        state_version: u64,
        snapshot_id: String,
        preempted_leases: usize,
    },
    PendingConfirm {
        state_version: u64,
        tx: PendingTransaction,
    },
}

/// Thread-safe kernel control plane enforcing all 4 AI safety guardrails,
/// isolated local proxies, diagnostics, and tri-state theme/locale preferences.
#[derive(Debug, Clone)]
pub struct ControlPlane {
    pub(crate) inner: Arc<RwLock<ControlPlaneState>>,
    pub(crate) proxies: IsolatedProxyManager,
    dialer_registry: Arc<StdRwLock<Arc<DialerRegistry>>>,
}

impl Default for ControlPlane {
    fn default() -> Self {
        Self::new(Profile::default(), Duration::from_secs(10))
    }
}

impl ControlPlane {
    pub fn new(profile: Profile, confirm_window: Duration) -> Self {
        let initial_snap = Snapshot {
            snapshot_id: "snap_0".to_string(),
            state_version: 1,
            created_at_ms: unix_now_ms(),
            mode: profile.mode,
            selected_outbound: profile.selected_outbound.clone(),
            profile: profile.clone(),
        };
        let (version_tx, _) = watch::channel(1u64);
        let state = ControlPlaneState {
            state_version: 1,
            next_seq: 1,
            profile,
            profile_path: None,
            rules_path: None,
            system_appearance: EffectiveTheme::Light,
            user_rules: Vec::new(),
            node_policies: BTreeMap::new(),
            base_rules: Vec::new(),
            overlay_leases: Vec::new(),
            snapshots: vec![initial_snap],
            audit_log: Vec::new(),
            pending_tx: None,
            pending_cancel: None,
            pins: AntiSelfLockoutPins::default(),
            fake_ip_pool: FakeIpPool::default(),
            geo_pack: Arc::new(GeoPackSnapshot::builtin()),
            catalog: LocaleCatalog::new(),
            confirm_window,
            version_tx,
        };
        Self {
            inner: Arc::new(RwLock::new(state)),
            proxies: IsolatedProxyManager::new(),
            dialer_registry: Arc::new(StdRwLock::new(Arc::new(
                DialerRegistry::with_core_defaults(),
            ))),
        }
    }

    /// Inject the full protocol `DialerRegistry` (e.g. `flx_proto::global_dialer_registry_arc()`)
    /// so `diagnose`, `isolated_proxy`, and default-outbound checks use real protocol dialers.
    pub fn set_dialer_registry(&self, registry: Arc<DialerRegistry>) {
        if let Ok(mut guard) = self.dialer_registry.write() {
            *guard = registry;
        }
    }

    pub fn set_isolated_proxy_conn_hook(
        &self,
        hook: Arc<dyn crate::isolated_proxy::hook::ProxyConnHook>,
    ) {
        self.proxies.set_conn_hook(hook);
    }

    /// Return the active `DialerRegistry` bound to this `ControlPlane`.
    pub fn dialer_registry(&self) -> Arc<DialerRegistry> {
        self.dialer_registry
            .read()
            .map(|g| Arc::clone(&g))
            .unwrap_or_else(|_| Arc::new(DialerRegistry::with_core_defaults()))
    }

    /// Build an executable `Outbound` for `node` using this control plane's `DialerRegistry`.
    pub fn build_outbound_for_node(&self, node: &OutboundNode) -> Arc<dyn Outbound> {
        self.dialer_registry().build_outbound(node)
    }

    pub async fn set_profile_path(&self, path: PathBuf) {
        self.inner.write().await.profile_path = Some(path);
    }

    pub async fn set_system_appearance(&self, appearance: EffectiveTheme) {
        self.inner.write().await.system_appearance = appearance;
    }

    /// Hot-swap the active GeoIP/GeoSite snapshot used by `build_routing_engine`.
    pub async fn set_geo_pack(&self, snap: Arc<GeoPackSnapshot>) {
        self.inner.write().await.geo_pack = snap;
    }

    /// Lightweight read-only snapshot of the monotonic `state_version` counter (zero clones).
    pub async fn state_version(&self) -> u64 {
        self.inner.read().await.state_version
    }

    pub async fn status(&self) -> StatusView {
        let mut st = self.inner.write().await;
        prune_expired_leases(&mut st);
        let active_locale = st.catalog.resolve_locale(&st.profile.locale);
        let effective_theme = st.profile.theme.resolve_effective(st.system_appearance);
        let active_isolated_proxies = self.proxies.list().await.len();
        StatusView {
            state_version: st.state_version,
            mode: st.profile.mode,
            selected_outbound: st.profile.selected_outbound.clone(),
            theme: st.profile.theme,
            effective_theme,
            locale: st.profile.locale.clone(),
            active_locale,
            fake_ip: st.profile.fake_ip,
            sniffing: st.profile.sniffing,
            kill_switch: st.profile.kill_switch,
            node_count: st.profile.nodes.len(),
            active_leases: st.overlay_leases.len(),
            active_isolated_proxies,
            pending_tx: st.pending_tx.clone(),
        }
    }

    pub async fn list_nodes(&self) -> Vec<OutboundNode> {
        self.inner.read().await.profile.nodes.clone()
    }

    pub async fn pins(&self) -> AntiSelfLockoutPins {
        self.inner.read().await.pins.clone()
    }

    pub async fn import_nodes(
        &self,
        actor: &Actor,
        nodes: Vec<OutboundNode>,
        reason: &str,
    ) -> (u64, usize) {
        let started = Instant::now();
        let mut st = self.inner.write().await;
        let mut next_profile = st.profile.clone();
        let mut added = 0usize;
        for node in nodes {
            if is_reserved_outbound_name(&node.name) {
                continue;
            }
            if let Some(existing) = next_profile.nodes.iter_mut().find(|n| n.name == node.name) {
                *existing = node;
            } else {
                next_profile.nodes.push(node);
            }
            added += 1;
        }
        if persist_profile_candidate(&st, &next_profile).is_err() {
            return (st.state_version, 0);
        }
        st.profile = next_profile;
        bump_version(&mut st);
        let count_s = added.to_string();
        record_audit(
            &mut st,
            "import_nodes",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            None,
            Some(format!("imported={added}")),
            MessageKey::AuditNodeImported,
            params(&[("count", &count_s)]),
        );
        (st.state_version, added)
    }

    pub async fn set_preferences(
        &self,
        actor: &Actor,
        theme: Option<&str>,
        locale: Option<&str>,
        reason: &str,
    ) -> Result<StatusView, GuardrailError> {
        let started = Instant::now();
        let mut st = self.inner.write().await;
        let before = format!(
            "theme={},locale={}",
            st.profile.theme.as_str(),
            st.profile.locale
        );

        let mut next_profile = st.profile.clone();
        if let Some(t_raw) = theme {
            let parsed =
                ThemeMode::parse(t_raw).map_err(|_| GuardrailError::invalid_theme(t_raw))?;
            next_profile.set_theme(parsed);
        }
        if let Some(l_raw) = locale {
            next_profile
                .set_locale(l_raw)
                .map_err(|_| GuardrailError::invalid_locale(l_raw))?;
        }
        persist_profile_candidate(&st, &next_profile)?;
        st.profile = next_profile;
        bump_version(&mut st);
        let after = format!(
            "theme={},locale={}",
            st.profile.theme.as_str(),
            st.profile.locale
        );
        let t_str = st.profile.theme.as_str().to_string();
        let l_str = st.profile.locale.clone();
        record_audit(
            &mut st,
            "preferences_update",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            Some(before),
            Some(after),
            MessageKey::AuditPreferencesUpdated,
            params(&[("theme", &t_str), ("locale", &l_str)]),
        );
        drop(st);
        Ok(self.status().await)
    }

    /// Update Kill Switch `armed` state through `ControlPlane` with actor enforcement & audit trail.
    /// Guardrail: AI actors are forbidden from disarming (`armed = false`) the Kill Switch.
    pub async fn set_kill_switch(
        &self,
        actor: &Actor,
        armed: Option<bool>,
        tunnel_healthy: Option<bool>,
        reason: &str,
    ) -> Result<(u64, bool), GuardrailError> {
        let started = Instant::now();
        let mut st = self.inner.write().await;
        let before = format!("armed={}", st.profile.kill_switch);
        if actor.is_ai() && armed == Some(false) {
            record_audit(
                &mut st,
                "killswitch_ai_disarm_reject",
                ResponseCode::PinnedByAntiSelfLockout,
                started.elapsed().as_millis() as u64,
                actor,
                reason,
                None,
                Some(before),
                Some("rejected=ai_cannot_disarm_kill_switch".to_string()),
                MessageKey::ErrPinnedByAntiSelfLockout,
                params(&[("target", "kill_switch")]),
            );
            return Err(GuardrailError::pinned("kill_switch"));
        }

        let mut next_profile = st.profile.clone();
        if let Some(a) = armed {
            next_profile.kill_switch = a;
        }
        persist_profile_candidate(&st, &next_profile)?;
        st.profile = next_profile;
        let ver = bump_version(&mut st);
        let after = match tunnel_healthy {
            Some(h) => format!("armed={},tunnel_healthy={h}", st.profile.kill_switch),
            None => format!("armed={}", st.profile.kill_switch),
        };
        let ver_s = ver.to_string();
        record_audit(
            &mut st,
            "killswitch_set",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            Some(before),
            Some(after),
            MessageKey::StatusConnected,
            params(&[("version", &ver_s)]),
        );
        Ok((ver, st.profile.kill_switch))
    }

    /// Subscribe to monotonic `state_version` notifications (fires on mode/node/rule/2PC rollback).
    pub async fn subscribe_state_version(&self) -> watch::Receiver<u64> {
        self.inner.read().await.version_tx.subscribe()
    }

    /// Add a permanent base routing rule and bump state_version.
    pub async fn add_base_rule(&self, rule: RouteRule) -> u64 {
        let mut st = self.inner.write().await;
        st.base_rules.push(rule);
        bump_version(&mut st)
    }

    /// Reverse-lookup a domain from the control plane's Fake-IP pool.
    pub async fn lookup_fake_ip(&self, ip: Ipv4Addr) -> Option<String> {
        self.inner
            .read()
            .await
            .fake_ip_pool
            .lookup_domain(ip)
            .map(String::from)
    }

    /// Build a live `RoutingSnapshot` combining AI overlay leases, per-node policies, permanent rules, and profile.
    pub async fn routing_snapshot(&self) -> RoutingSnapshot {
        let mut st = self.inner.write().await;
        prune_expired_leases(&mut st);
        let engine = build_routing_engine(&st);
        RoutingSnapshot {
            state_version: st.state_version,
            mode: st.profile.mode,
            selected_outbound: st.profile.selected_outbound.clone(),
            nodes: st.profile.nodes.clone(),
            engine,
            fake_ip: st.profile.fake_ip,
            sniffing: st.profile.sniffing,
            kill_switch: st.profile.kill_switch,
        }
    }
}
