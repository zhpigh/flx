//! V1 ControlPlane operations:
//! - Single-node upsert with strict `dialer_proxy` cycle & hop-depth validation (`nodes.upsert`)
//! - Atomic profile/rules snapshot export & disk-first restore for `.flxbackup` (`backup.export/import`)

use std::collections::BTreeMap;

use flx_i18n::{MessageKey, ResponseCode, params};

use crate::config::clash_dialer::validate_dialer_proxy_chains_strict;
use crate::config::{
    OutboundNode, OutboundNodeView, Profile, is_reserved_outbound_name, sanitize_outbound_node,
    sanitize_profile,
};
use crate::plane::PlaneContext;
use crate::routing::{NodePolicy, UserRouteRule, save_rules_document_atomic};
use crate::safety::engine::ControlPlane;
use crate::safety::state::{
    bump_version, persist_human_profile_candidate, preempt_ai_state,
    profile_baseline_for_human_mutation, record_audit_with_context,
};
use crate::safety::{Actor, GuardrailError};

impl ControlPlane {
    /// Export an atomic consistent snapshot of `(Profile, Vec<UserRouteRule>, BTreeMap<String, NodePolicy>)`.
    pub async fn export_backup_state(
        &self,
    ) -> (Profile, Vec<UserRouteRule>, BTreeMap<String, NodePolicy>) {
        let st = self.inner.read().await;
        (
            st.profile.clone(),
            st.user_rules.clone(),
            st.node_policies.clone(),
        )
    }

    /// Human-only single-node upsert persisting `dialer_proxy` with strict acyclic chain validation.
    pub async fn upsert_single_node_with_context(
        &self,
        actor: &Actor,
        mut node: OutboundNode,
        preserve_existing_credentials: bool,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, OutboundNodeView, usize), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "nodes.upsert",
                    reason,
                    "untrusted_external cannot mutate outbound nodes",
                    ctx,
                )
                .await);
        }
        if !actor.is_human() {
            return Err(GuardrailError::unauthorized(
                "nodes.upsert",
                "single-node upsert is strictly human-only; AI actors are forbidden",
            ));
        }

        let _ = sanitize_outbound_node(&mut node);
        if node.name.trim().is_empty() {
            return Err(GuardrailError::invalid_argument(
                "name",
                "node name cannot be empty",
            ));
        }
        if is_reserved_outbound_name(&node.name) {
            return Err(GuardrailError::invalid_argument(
                "name",
                "cannot overwrite built-in 'direct' or 'reject' outbound",
            ));
        }
        if node.server.trim().is_empty() || node.port == 0 {
            return Err(GuardrailError::invalid_argument(
                "server",
                "proxy node requires non-empty server and port 1..=65535",
            ));
        }

        // Canonicalize `dialer-proxy` alias into `dialer_proxy` and strip blank values.
        if let Some(dp) = node.transport_options.remove("dialer-proxy")
            && !node.transport_options.contains_key("dialer_proxy")
        {
            node.transport_options
                .insert("dialer_proxy".to_string(), dp);
        }
        if let Some(dp) = node.transport_options.get("dialer_proxy").cloned() {
            let trimmed = dp.trim().to_string();
            if trimmed.is_empty() {
                node.transport_options.remove("dialer_proxy");
            } else {
                node.transport_options
                    .insert("dialer_proxy".to_string(), trimmed);
            }
        }

        let mut st = self.inner.write().await;
        let mut next = profile_baseline_for_human_mutation(&st);

        if let Some(existing) = next.nodes.iter_mut().find(|n| n.name == node.name) {
            if preserve_existing_credentials && node.credential_ref.is_none() {
                node.credential_ref = existing.credential_ref.clone();
            }
            *existing = node.clone();
        } else {
            next.nodes.push(node.clone());
        }

        // Validate full `dialer_proxy` graph (catches self-cycle, indirect cycle, >4 hops, missing hop).
        validate_dialer_proxy_chains_strict(&next.nodes, &[])
            .map_err(|e| GuardrailError::invalid_argument("dialer_proxy", &e.to_string()))?;

        persist_human_profile_candidate(&st, &next)?;
        let _ = preempt_ai_state(&mut st, actor, reason);
        let total_nodes = next.nodes.len();
        st.profile = next;
        let sv = bump_version(&mut st);

        let view = node.to_redacted_view();
        let detail = format!(
            "node={},protocol={},dialer_proxy={}",
            node.name,
            node.protocol.as_str(),
            node.transport_options
                .get("dialer_proxy")
                .map(String::as_str)
                .unwrap_or("none")
        );
        record_audit_with_context(
            &mut st,
            "node_upsert",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            None,
            Some(detail),
            MessageKey::AuditNodeImported,
            params(&[("count", "1")]),
            ctx,
        );
        Ok((sv, view, total_nodes))
    }

    /// Atomically restore `Profile`, `user_rules`, and `node_policies` from a validated `.flxbackup`.
    pub async fn restore_backup_state_with_context(
        &self,
        actor: &Actor,
        mut profile: Profile,
        user_rules: Vec<UserRouteRule>,
        node_policies: BTreeMap<String, NodePolicy>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<u64, GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "backup.import",
                    reason,
                    "untrusted_external cannot restore backup",
                    ctx,
                )
                .await);
        }
        if !actor.is_human() {
            return Err(GuardrailError::unauthorized(
                "backup.import",
                "backup restore is strictly human-only; AI actors are forbidden",
            ));
        }

        let _ = sanitize_profile(&mut profile);
        // Ensure built-in direct/reject outbounds always exist.
        if !profile.nodes.iter().any(|n| n.name == "direct") {
            profile.nodes.insert(
                0,
                OutboundNode::builtin("direct", crate::config::OutboundProtocol::Direct),
            );
        }
        if !profile.nodes.iter().any(|n| n.name == "reject") {
            profile.nodes.push(OutboundNode::builtin(
                "reject",
                crate::config::OutboundProtocol::Reject,
            ));
        }
        validate_dialer_proxy_chains_strict(&profile.nodes, &[])
            .map_err(|e| GuardrailError::invalid_argument("profile", &e.to_string()))?;

        let mut st = self.inner.write().await;
        let prev_profile = st.profile.clone();

        // Disk-first atomic persistence with rollback if the second file fails.
        persist_human_profile_candidate(&st, &profile)?;
        if let Some(ref rules_path) = st.rules_path
            && let Err(e) = save_rules_document_atomic(rules_path, &user_rules, &node_policies)
        {
            let _ = persist_human_profile_candidate(&st, &prev_profile);
            return Err(GuardrailError::invalid_argument(
                "rules_path",
                &e.to_string(),
            ));
        }

        let _ = preempt_ai_state(&mut st, actor, reason);
        st.profile = profile;
        st.user_rules = user_rules;
        st.node_policies = node_policies;
        let sv = bump_version(&mut st);
        let detail = format!(
            "nodes={},rules={},policies={}",
            st.profile.nodes.len(),
            st.user_rules.len(),
            st.node_policies.len()
        );
        record_audit_with_context(
            &mut st,
            "backup_import",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            None,
            Some(detail),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok(sv)
    }
}
