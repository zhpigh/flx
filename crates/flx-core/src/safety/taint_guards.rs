use std::collections::BTreeMap;

use flx_i18n::{MessageKey, ResponseCode};

use crate::config::{OutboundNode, RoutingMode, is_reserved_outbound_name};
use crate::plane::PlaneContext;
use crate::safety::engine::{ChangeOutcome, ControlPlane};
use crate::safety::state::{
    bump_version, persist_profile_candidate, preempt_ai_state, record_audit_with_context,
};
use crate::safety::{Actor, GuardrailError, Snapshot, StatusView};

impl ControlPlane {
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
                .reject_untrusted_action(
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
                .reject_untrusted_action(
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
                .reject_untrusted_action(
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
                .reject_untrusted_action(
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
                .reject_untrusted_action(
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
                .reject_untrusted_action(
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

    pub async fn confirm_transaction_with_context(
        &self,
        actor: &Actor,
        tx_id: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, RoutingMode, String), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "tx.confirm",
                    "confirm pending transaction",
                    "untrusted_external cannot confirm 2PC transaction",
                    ctx,
                )
                .await);
        }
        self.confirm_transaction(actor, tx_id).await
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
                .reject_untrusted_action(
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

    pub async fn revoke_lease_with_context(
        &self,
        actor: &Actor,
        lease_id: &str,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<u64, GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "lease.revoke",
                    reason,
                    "untrusted_external cannot revoke rule leases",
                    ctx,
                )
                .await);
        }
        self.revoke_lease(actor, lease_id, reason).await
    }

    pub async fn revoke_isolated_proxy_with_context(
        &self,
        actor: &Actor,
        proxy_id: &str,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<u64, GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "isolated_proxy.revoke",
                    reason,
                    "untrusted_external cannot revoke isolated proxies",
                    ctx,
                )
                .await);
        }
        self.revoke_isolated_proxy(actor, proxy_id, reason).await
    }

    /// Record an audited subsystem mutation (e.g., `mesh.expose`) under the authoritative
    /// `ControlPlane` monotonic `state_version` and five-plane audit ledger (L-008).
    pub async fn record_audited_mutation(
        &self,
        actor: &Actor,
        stage: &str,
        reason: &str,
        after_detail: String,
        ctx: &PlaneContext,
    ) -> Result<u64, GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    stage,
                    reason,
                    "untrusted_external cannot perform audited subsystem mutation",
                    ctx,
                )
                .await);
        }
        let mut st = self.inner.write().await;
        bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            stage,
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            None,
            Some(after_detail),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok(st.state_version)
    }

    /// Upsert subscription/grouped nodes into the profile with taint guard & human preemption,
    /// leaving `state_version` bump & sanitized audit entry to `record_audited_mutation`.
    pub async fn upsert_group_nodes_with_context(
        &self,
        actor: &Actor,
        nodes: Vec<OutboundNode>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(usize, usize), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "sub.fetch",
                    reason,
                    "untrusted_external cannot import subscription nodes",
                    ctx,
                )
                .await);
        }
        let mut st = self.inner.write().await;
        let mut next_profile = st.profile.clone();
        let mut imported = 0usize;
        for mut node in nodes {
            if is_reserved_outbound_name(&node.name) {
                continue;
            }
            node.last_rtt_ms = None;
            if let Some(existing) = next_profile.nodes.iter_mut().find(|n| n.name == node.name) {
                *existing = node;
            } else {
                next_profile.nodes.push(node);
            }
            imported += 1;
        }
        persist_profile_candidate(&st, &next_profile)?;
        if actor.is_human() {
            let _ = preempt_ai_state(&mut st, actor, reason);
        }
        st.profile = next_profile;
        Ok((imported, st.profile.nodes.len()))
    }

    /// Remove a named outbound node with taint guard, human preemption, `"direct"` protection,
    /// safe fallback to `"direct"`, persistence, and sanitized audit logging.
    pub async fn remove_node_with_context(
        &self,
        actor: &Actor,
        name: &str,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, bool, String), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "nodes.remove",
                    reason,
                    "untrusted_external cannot remove permanent nodes",
                    ctx,
                )
                .await);
        }
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("direct") {
            return Err(GuardrailError::invalid_argument(
                "name",
                if trimmed.is_empty() {
                    "node name cannot be empty"
                } else {
                    "cannot remove built-in 'direct' outbound"
                },
            ));
        }
        let mut st = self.inner.write().await;
        let mut next_profile = st.profile.clone();
        let was_selected = next_profile.selected_outbound == trimmed;
        let removed = next_profile
            .remove_node(trimmed)
            .map_err(|e| GuardrailError::invalid_argument("name", &e.to_string()))?;
        if !removed {
            return Err(GuardrailError::not_found(trimmed));
        }
        persist_profile_candidate(&st, &next_profile)?;
        if actor.is_human() {
            let _ = preempt_ai_state(&mut st, actor, reason);
        }
        st.profile = next_profile;
        let selected_outbound = st.profile.selected_outbound.clone();
        let ver = bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "node_remove",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            Some(format!("name={trimmed}")),
            Some(format!(
                "removed={trimmed},selected_outbound={selected_outbound},fell_back_to_direct={was_selected}"
            )),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok((ver, was_selected, selected_outbound))
    }
}
