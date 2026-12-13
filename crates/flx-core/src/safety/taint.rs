use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use flx_i18n::{MessageKey, ResponseCode, params, redact_sensitive};

use crate::config::{OutboundNode, RoutingMode};
use crate::isolated_proxy::IsolatedProxyInfo;
use crate::outbound::build_outbound;
use crate::plane::{MAX_UNTRUSTED_TTL_SECS, PlaneContext};
use crate::routing::{RouteRule, RuleExpr};
use crate::safety::engine::{ChangeOutcome, ControlPlane};
use crate::safety::ops::MAX_TTL_SECS;
use crate::safety::state::{
    bump_version, prune_expired_leases, record_audit_with_context, unix_now_ms,
};
use crate::safety::{Actor, GuardrailError, Snapshot, StatusView, TempRuleLease};

fn effective_actor_for_taint(actor: &Actor, ctx: &PlaneContext) -> Actor {
    if ctx.trust.is_untrusted() {
        Actor::Ai(format!("untrusted:{}", actor.actor_id()))
    } else {
        actor.clone()
    }
}

fn validate_ttl_for_context(ttl: Duration, ctx: &PlaneContext) -> Result<(), GuardrailError> {
    if ttl.is_zero() || ttl > Duration::from_secs(MAX_TTL_SECS) {
        return Err(GuardrailError::invalid_argument(
            "ttl_secs",
            "ttl must be > 0 and <= 86400 seconds",
        ));
    }
    if ctx.trust.is_untrusted() && ttl > Duration::from_secs(MAX_UNTRUSTED_TTL_SECS) {
        return Err(GuardrailError::tainted(
            "ephemeral_ttl",
            &format!("untrusted_external TTL must be <= {MAX_UNTRUSTED_TTL_SECS}s"),
        ));
    }
    Ok(())
}

impl ControlPlane {
    async fn reject_tainted(
        &self,
        actor: &Actor,
        action: &str,
        reason: &str,
        detail: &str,
        ctx: &PlaneContext,
    ) -> GuardrailError {
        let mut st = self.inner.write().await;
        record_audit_with_context(
            &mut st,
            "taint_guard_reject",
            ResponseCode::Unauthorized,
            0,
            actor,
            reason,
            None,
            None,
            Some(format!("blocked_action={action},detail={detail}")),
            MessageKey::ErrUnauthorized,
            BTreeMap::new(),
            ctx,
        );
        GuardrailError::tainted(action, detail)
    }

    /// Add an ephemeral TTL-scoped rule carrying five-plane `client_plane`/`qos_class`/`trust` metadata.
    /// Enforces both Anti-Self-Lockout pins and `UntrustedExternal` short-TTL (`<= 300s`) taint isolation.
    pub async fn add_temp_rule_with_context(
        &self,
        actor: &Actor,
        expr: RuleExpr,
        outbound: String,
        ttl: Duration,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, TempRuleLease), GuardrailError> {
        let started = Instant::now();
        let eff_actor = effective_actor_for_taint(actor, ctx);
        if let Err(err) = validate_ttl_for_context(ttl, ctx) {
            if ctx.trust.is_untrusted() {
                let _ = self
                    .reject_tainted(
                        &eff_actor,
                        "lease.add",
                        reason,
                        "ttl exceeds untrusted 300s cap",
                        ctx,
                    )
                    .await;
            }
            return Err(err);
        }

        let mut st = self.inner.write().await;
        prune_expired_leases(&mut st);

        if eff_actor.is_ai()
            && let Some(pinned) = st.pins.conflicts_with_expr(&expr)
        {
            record_audit_with_context(
                &mut st,
                "anti_self_lockout_reject",
                ResponseCode::PinnedByAntiSelfLockout,
                started.elapsed().as_millis() as u64,
                &eff_actor,
                reason,
                None,
                None,
                Some(format!("blocked_pinned={pinned}")),
                MessageKey::ErrPinnedByAntiSelfLockout,
                params(&[("target", &pinned)]),
                ctx,
            );
            return Err(GuardrailError::pinned(&pinned));
        }

        let lease_id = format!("lease_{}", st.next_seq);
        st.next_seq += 1;
        let now_ms = unix_now_ms();
        let ttl_ms = u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX);
        let lease = TempRuleLease {
            lease_id: lease_id.clone(),
            rule: RouteRule {
                id: lease_id.clone(),
                expr,
                outbound,
            },
            actor_id: eff_actor.actor_id(),
            reason: redact_sensitive(reason),
            created_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(ttl_ms),
            client_plane: ctx.client_plane,
            qos_class: ctx.qos_class,
            trust: ctx.trust,
        };
        st.overlay_leases.push(lease.clone());
        bump_version(&mut st);
        let ttl_s = ttl.as_secs().to_string();
        record_audit_with_context(
            &mut st,
            "temp_rule_add",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            &eff_actor,
            reason,
            None,
            None,
            Some(format!("lease={lease_id},ttl_secs={ttl_s}")),
            MessageKey::AuditTempRuleAdded,
            params(&[("rule", &lease_id), ("ttl_secs", &ttl_s)]),
            ctx,
        );
        Ok((st.state_version, lease))
    }

    /// Spawn a TTL-scoped isolated local proxy carrying five-plane metadata and taint guard enforcement.
    pub async fn create_isolated_proxy_with_context(
        &self,
        actor: &Actor,
        outbound_name: &str,
        ttl: Duration,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, IsolatedProxyInfo), GuardrailError> {
        let started = Instant::now();
        let eff_actor = effective_actor_for_taint(actor, ctx);
        if let Err(err) = validate_ttl_for_context(ttl, ctx) {
            if ctx.trust.is_untrusted() {
                let _ = self
                    .reject_tainted(
                        &eff_actor,
                        "isolated_proxy.create",
                        reason,
                        "ttl exceeds untrusted 300s cap",
                        ctx,
                    )
                    .await;
            }
            return Err(err);
        }

        let (proxy_id, node) = {
            let mut st = self.inner.write().await;
            let node = st
                .profile
                .nodes
                .iter()
                .find(|n| n.name == outbound_name)
                .cloned()
                .ok_or_else(|| GuardrailError::not_found(outbound_name))?;
            let id = format!("px_{}", st.next_seq);
            st.next_seq += 1;
            (id, node)
        };

        let outbound = build_outbound(&node);
        let info = self
            .proxies
            .create_with_context(
                proxy_id,
                outbound,
                eff_actor.actor_id(),
                redact_sensitive(reason),
                ttl,
                ctx,
            )
            .await
            .map_err(|e| GuardrailError::invalid_argument("isolated_proxy", &e.to_string()))?;

        let mut st = self.inner.write().await;
        bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "isolated_proxy_create",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            &eff_actor,
            reason,
            None,
            None,
            Some(format!(
                "proxy_id={},listen={}",
                info.proxy_id, info.listen_addr
            )),
            MessageKey::AuditIsolatedProxyCreated,
            params(&[
                ("proxy_id", &info.proxy_id),
                ("listen_addr", &info.listen_addr),
                ("outbound", &info.outbound),
            ]),
            ctx,
        );
        Ok((st.state_version, info))
    }

    pub async fn set_preferences_with_context(
        &self,
        actor: &Actor,
        theme: Option<&str>,
        locale: Option<&str>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<StatusView, GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_tainted(
                    actor,
                    "preferences.set",
                    reason,
                    "untrusted_external cannot mutate permanent profile preferences",
                    ctx,
                )
                .await);
        }
        self.set_preferences(actor, theme, locale, reason).await
    }

    pub async fn import_nodes_with_context(
        &self,
        actor: &Actor,
        nodes: Vec<OutboundNode>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, usize), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_tainted(
                    actor,
                    "nodes.import",
                    reason,
                    "untrusted_external cannot mutate permanent node inventory",
                    ctx,
                )
                .await);
        }
        Ok(self.import_nodes(actor, nodes, reason).await)
    }

    pub async fn set_kill_switch_with_context(
        &self,
        actor: &Actor,
        armed: Option<bool>,
        tunnel_healthy: Option<bool>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, bool), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_tainted(
                    actor,
                    "killswitch.set",
                    reason,
                    "untrusted_external cannot disarm or alter kill switch",
                    ctx,
                )
                .await);
        }
        self.set_kill_switch(actor, armed, tunnel_healthy, reason)
            .await
    }

    pub async fn human_preempt_with_context(
        &self,
        human_id: &str,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, usize), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_tainted(
                    &Actor::Ai(format!("untrusted:{human_id}")),
                    "human.preempt",
                    reason,
                    "untrusted_external cannot preempt as Human",
                    ctx,
                )
                .await);
        }
        Ok(self.human_preempt(human_id, reason).await)
    }

    pub async fn propose_mode_switch_with_context(
        &self,
        actor: &Actor,
        target_mode: RoutingMode,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<ChangeOutcome, GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_tainted(
                    actor,
                    "mode.set",
                    reason,
                    "untrusted_external cannot change global routing mode",
                    ctx,
                )
                .await);
        }
        self.propose_mode_switch(actor, target_mode, reason).await
    }

    pub async fn propose_select_node_with_context(
        &self,
        actor: &Actor,
        node_name: &str,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<ChangeOutcome, GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_tainted(
                    actor,
                    "node.select",
                    reason,
                    "untrusted_external cannot change primary outbound node",
                    ctx,
                )
                .await);
        }
        self.propose_select_node(actor, node_name, reason).await
    }

    pub async fn rollback_with_context(
        &self,
        actor: &Actor,
        snapshot_id: Option<&str>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, Snapshot), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_tainted(
                    actor,
                    "rollback",
                    reason,
                    "untrusted_external cannot trigger profile rollback",
                    ctx,
                )
                .await);
        }
        self.rollback(actor, snapshot_id, reason).await
    }
}
