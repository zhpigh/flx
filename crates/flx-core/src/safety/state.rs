use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_i18n::{LocaleCatalog, MessageKey, ResponseCode, params, redact_sensitive};
use tokio::sync::{oneshot, watch};

use crate::config::{EffectiveTheme, Profile};
use crate::dns::FakeIpPool;
use crate::plane::PlaneContext;
use crate::routing::{
    GeoPackSnapshot, NodePolicy, RouteRule, RoutingEngine, RuleExpr, UserRouteRule,
};
use crate::safety::{
    Actor, AntiSelfLockoutPins, AuditEntry, GuardrailError, PendingTransaction, Snapshot,
    TempRuleLease,
};

pub(crate) struct ControlPlaneState {
    pub state_version: u64,
    pub next_seq: u64,
    pub profile: Profile,
    pub profile_path: Option<PathBuf>,
    pub rules_path: Option<PathBuf>,
    pub system_appearance: EffectiveTheme,
    pub user_rules: Vec<UserRouteRule>,
    pub node_policies: BTreeMap<String, NodePolicy>,
    pub base_rules: Vec<RouteRule>,
    pub overlay_leases: Vec<TempRuleLease>,
    pub snapshots: Vec<Snapshot>,
    pub audit_log: Vec<AuditEntry>,
    pub pending_tx: Option<PendingTransaction>,
    pub pending_cancel: Option<oneshot::Sender<()>>,
    pub pins: AntiSelfLockoutPins,
    pub fake_ip_pool: FakeIpPool,
    pub geo_pack: Arc<GeoPackSnapshot>,
    pub catalog: LocaleCatalog,
    pub confirm_window: Duration,
    pub version_tx: watch::Sender<u64>,
}

/// Compile the 4-layer `RoutingEngine` from current authoritative `ControlPlaneState`.
pub(crate) fn build_routing_engine(st: &ControlPlaneState) -> RoutingEngine {
    let mut ai_overlay = Vec::new();
    let mut base_rules = Vec::new();
    for lease in &st.overlay_leases {
        if lease.actor_id.starts_with("ai:") {
            ai_overlay.push(lease.rule.clone());
        } else {
            base_rules.push(lease.rule.clone());
        }
    }
    for ur in &st.user_rules {
        if ur.enabled {
            base_rules.push(ur.to_route_rule());
        }
    }
    base_rules.extend(st.base_rules.clone());
    base_rules.push(RouteRule {
        id: "builtin:sensitive_direct".to_string(),
        expr: RuleExpr::ServicePack("sensitive_direct".to_string()),
        outbound: "direct".to_string(),
    });
    base_rules.push(RouteRule {
        id: "builtin:china_direct".to_string(),
        expr: RuleExpr::ServicePack("china_direct".to_string()),
        outbound: "direct".to_string(),
    });
    base_rules.push(RouteRule {
        id: "builtin:geoip_cn_direct".to_string(),
        expr: RuleExpr::GeoIp("CN".to_string()),
        outbound: "direct".to_string(),
    });
    base_rules.push(RouteRule {
        id: "builtin:geosite_cn_direct".to_string(),
        expr: RuleExpr::GeoSite("CN".to_string()),
        outbound: "direct".to_string(),
    });
    RoutingEngine::compile_with_policies(
        &ai_overlay,
        &base_rules,
        &st.node_policies,
        &st.profile.selected_outbound,
    )
    .with_geo_pack(Arc::clone(&st.geo_pack))
}

pub(crate) fn bump_version(st: &mut ControlPlaneState) -> u64 {
    st.state_version += 1;
    let _ = st.version_tx.send(st.state_version);
    st.state_version
}

impl std::fmt::Debug for ControlPlaneState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlPlaneState")
            .field("state_version", &self.state_version)
            .field("mode", &self.profile.mode)
            .field("selected_outbound", &self.profile.selected_outbound)
            .field("active_leases", &self.overlay_leases.len())
            .field("pending_tx", &self.pending_tx)
            .finish()
    }
}

pub(crate) fn prune_expired_leases(st: &mut ControlPlaneState) {
    let now = unix_now_ms();
    st.overlay_leases.retain(|l| l.expires_at_ms > now);
}

pub(crate) fn preempt_ai_state(st: &mut ControlPlaneState, actor: &Actor, reason: &str) -> usize {
    let mut preempted = 0usize;
    let before = st.overlay_leases.len();
    st.overlay_leases.retain(|l| !l.actor_id.starts_with("ai:"));
    preempted += before - st.overlay_leases.len();

    let mut restored_snap: Option<String> = None;
    if st
        .pending_tx
        .as_ref()
        .is_some_and(|tx| tx.actor_id.starts_with("ai:"))
    {
        if let Some(cancel) = st.pending_cancel.take() {
            let _ = cancel.send(());
        }
        if let Some(tx) = st.pending_tx.take() {
            if let Some(snap) = st
                .snapshots
                .iter()
                .find(|s| s.snapshot_id == tx.snapshot_id)
                .cloned()
            {
                st.profile.mode = snap.mode;
                st.profile.selected_outbound = snap.selected_outbound;
            }
            restored_snap = Some(tx.snapshot_id);
        }
        preempted += 1;
    }

    if preempted > 0 {
        let count_s = preempted.to_string();
        record_audit(
            st,
            "human_preemption",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            restored_snap,
            None,
            Some(format!(
                "preempted={preempted},mode={},outbound={}",
                st.profile.mode.as_str(),
                st.profile.selected_outbound
            )),
            MessageKey::AuditHumanPreemption,
            params(&[("count", &count_s)]),
        );
    }
    preempted
}

/// Compute the post-preemption baseline `Profile` for a Human mutation WITHOUT mutating `st`
/// (L-006). If an AI 2PC transaction is pending, restores its pre-2PC `mode`/`selected_outbound`
/// onto the cloned candidate so fallback calculations and disk writes never inherit unconfirmed
/// AI state.
pub(crate) fn profile_baseline_for_human_mutation(st: &ControlPlaneState) -> Profile {
    let mut base = st.profile.clone();
    if let Some(ref tx) = st.pending_tx
        && tx.actor_id.starts_with("ai:")
        && let Some(snap) = st
            .snapshots
            .iter()
            .find(|s| s.snapshot_id == tx.snapshot_id)
    {
        base.mode = snap.mode;
        base.selected_outbound = snap.selected_outbound.clone();
    }
    base
}

/// Persist a candidate `Profile` for a Human mutation that will preempt any pending AI 2PC
/// transaction immediately after disk commit succeeds (RSI #09 + L-006).
///
/// Unlike [`persist_profile_candidate`], this preserves `candidate`'s post-preemption fallback
/// `selected_outbound` when an AI 2PC transaction is about to be preempted, while still guarding
/// against leaking an unconfirmed Human 2PC transaction.
pub(crate) fn persist_human_profile_candidate(
    st: &ControlPlaneState,
    candidate: &Profile,
) -> Result<(), GuardrailError> {
    let Some(ref path) = st.profile_path else {
        return Ok(());
    };
    let res = if let Some(ref tx) = st.pending_tx
        && !tx.actor_id.starts_with("ai:")
    {
        let mut clean = candidate.clone();
        if let Some(snap) = st
            .snapshots
            .iter()
            .find(|s| s.snapshot_id == tx.snapshot_id)
        {
            clean.mode = snap.mode;
            let snap_exists = crate::config::is_reserved_outbound_name(&snap.selected_outbound)
                || crate::routing::is_auto_policy_target(&snap.selected_outbound)
                || clean.nodes.iter().any(|n| n.name == snap.selected_outbound);
            if snap_exists {
                clean.selected_outbound = snap.selected_outbound.clone();
            }
        }
        clean.save_to_file(path)
    } else {
        candidate.save_to_file(path)
    };
    res.map_err(|e| GuardrailError::invalid_argument("profile_path", &e.to_string()))
}

/// Persist a candidate `Profile` to disk BEFORE committing in-memory state (RSI #09),
/// NEVER leaking unconfirmed 2PC `mode`/`selected_outbound` (L-006).
pub(crate) fn persist_profile_candidate(
    st: &ControlPlaneState,
    candidate: &Profile,
) -> Result<(), GuardrailError> {
    let Some(ref path) = st.profile_path else {
        return Ok(());
    };
    let res = if let Some(ref tx) = st.pending_tx {
        let mut clean = candidate.clone();
        if let Some(snap) = st
            .snapshots
            .iter()
            .find(|s| s.snapshot_id == tx.snapshot_id)
        {
            clean.mode = snap.mode;
            clean.selected_outbound = snap.selected_outbound.clone();
        }
        clean.save_to_file(path)
    } else {
        candidate.save_to_file(path)
    };
    res.map_err(|e| GuardrailError::invalid_argument("profile_path", &e.to_string()))
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn record_audit(
    st: &mut ControlPlaneState,
    stage: &str,
    code: ResponseCode,
    elapsed_ms: u64,
    actor: &Actor,
    reason: &str,
    snapshot_id: Option<String>,
    before: Option<String>,
    after: Option<String>,
    message_key: MessageKey,
    msg_params: BTreeMap<String, String>,
) {
    record_audit_with_context(
        st,
        stage,
        code,
        elapsed_ms,
        actor,
        reason,
        snapshot_id,
        before,
        after,
        message_key,
        msg_params,
        &PlaneContext::default(),
    );
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn record_audit_with_context(
    st: &mut ControlPlaneState,
    stage: &str,
    code: ResponseCode,
    elapsed_ms: u64,
    actor: &Actor,
    reason: &str,
    snapshot_id: Option<String>,
    before: Option<String>,
    after: Option<String>,
    message_key: MessageKey,
    msg_params: BTreeMap<String, String>,
    ctx: &PlaneContext,
) {
    let seq = st.next_seq;
    st.next_seq += 1;
    st.audit_log.push(AuditEntry {
        seq,
        state_version: st.state_version,
        timestamp_ms: unix_now_ms(),
        stage: stage.to_string(),
        code,
        elapsed_ms,
        actor_id: actor.actor_id(),
        reason: redact_sensitive(reason),
        snapshot_id,
        before: before.map(|s| redact_sensitive(&s)),
        after: after.map(|s| redact_sensitive(&s)),
        message_key,
        params: msg_params,
        client_plane: ctx.client_plane,
        qos_class: ctx.qos_class,
        trust: ctx.trust,
    });
}

pub(crate) fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
