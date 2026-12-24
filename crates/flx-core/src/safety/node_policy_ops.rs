//! Wave 16A Human-only rule toggle/reorder and per-node policy (`NodePolicy`) CRUD on `ControlPlane`.

use crate::VecMap;
use std::collections::{BTreeMap, HashSet};

use flx_i18n::{MessageKey, ResponseCode, params};

use crate::plane::PlaneContext;
use crate::routing::{
    MAX_NODE_POLICIES, NodePolicy, UserRouteRule, save_rules_document_atomic,
    validate_node_policy_name,
};
use crate::safety::engine::ControlPlane;
use crate::safety::state::{bump_version, preempt_ai_state, record_audit_with_context};
use crate::safety::{Actor, GuardrailError};

impl ControlPlane {
    /// Return all persistent per-node exclusive policies keyed by `node_name`.
    pub async fn list_node_policies(&self) -> BTreeMap<String, NodePolicy> {
        self.inner.read().await.node_policies.clone()
    }

    async fn enforce_human_rules_guard(
        &self,
        actor: &Actor,
        reason: &str,
        ctx: &PlaneContext,
        detail: &str,
    ) -> Result<(), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(actor, "rules.set", reason, detail, ctx)
                .await);
        }
        if !actor.is_human() {
            let mut st = self.inner.write().await;
            record_audit_with_context(
                &mut st,
                "rules_ai_permanent_reject",
                ResponseCode::Unauthorized,
                0,
                actor,
                reason,
                None,
                None,
                Some(format!("rejected={detail}")),
                MessageKey::ErrUnauthorized,
                BTreeMap::new(),
                ctx,
            );
            return Err(GuardrailError::unauthorized(
                "rules.set",
                "persistent routing rules and per-node policies are strictly human-only",
            ));
        }
        Ok(())
    }

    /// Atomically toggle a single user rule's `enabled` state (Human-only, disk-first).
    pub async fn toggle_user_rule_with_context(
        &self,
        actor: &Actor,
        rule_id: &str,
        enabled: bool,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, UserRouteRule, bool), GuardrailError> {
        self.enforce_human_rules_guard(actor, reason, ctx, "toggle_user_rule")
            .await?;
        let trimmed = rule_id.trim();
        if trimmed.is_empty() {
            return Err(GuardrailError::invalid_argument(
                "id",
                "rule id cannot be empty",
            ));
        }
        let mut st = self.inner.write().await;
        let mut next_rules = st.user_rules.clone();
        let Some(rule) = next_rules.iter_mut().find(|r| r.id == trimmed) else {
            return Err(GuardrailError::not_found(trimmed));
        };
        rule.enabled = enabled;
        let updated = rule.clone();
        let persisted = if let Some(ref path) = st.rules_path {
            save_rules_document_atomic(path, &next_rules, &st.node_policies)
                .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
            true
        } else {
            false
        };
        let _ = preempt_ai_state(&mut st, actor, reason);
        st.user_rules = next_rules;
        let ver = bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "rules_toggle",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            None,
            Some(format!(
                "rule_id={},enabled={}",
                updated.id, updated.enabled
            )),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok((ver, updated, persisted))
    }

    /// Atomically persist user drag-and-drop rule priority order (Human-only, disk-first).
    pub async fn reorder_user_rules_with_context(
        &self,
        actor: &Actor,
        order: &[String],
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, Vec<UserRouteRule>, bool), GuardrailError> {
        self.enforce_human_rules_guard(actor, reason, ctx, "reorder_user_rules")
            .await?;
        if order.is_empty() {
            return Err(GuardrailError::invalid_argument(
                "order",
                "order must contain at least one rule id",
            ));
        }
        let mut seen = HashSet::with_capacity(order.len());
        let mut clean_order = Vec::with_capacity(order.len());
        for raw_id in order {
            let id = raw_id.trim();
            if id.is_empty() || !seen.insert(id.to_string()) {
                return Err(GuardrailError::invalid_argument(
                    "order",
                    "order contains empty or duplicate rule id",
                ));
            }
            clean_order.push(id.to_string());
        }
        let mut st = self.inner.write().await;
        let mut by_id: VecMap<String, UserRouteRule> = st
            .user_rules
            .iter()
            .map(|r| (r.id.clone(), r.clone()))
            .collect();
        let mut next_rules = Vec::with_capacity(st.user_rules.len());
        for id in &clean_order {
            let Some(rule) = by_id.remove(id) else {
                return Err(GuardrailError::not_found(id));
            };
            next_rules.push(rule);
        }
        // Preserve relative order for any remaining rules not explicitly listed.
        for r in &st.user_rules {
            if let Some(rest) = by_id.remove(&r.id) {
                next_rules.push(rest);
            }
        }
        let persisted = if let Some(ref path) = st.rules_path {
            save_rules_document_atomic(path, &next_rules, &st.node_policies)
                .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
            true
        } else {
            false
        };
        let _ = preempt_ai_state(&mut st, actor, reason);
        st.user_rules = next_rules.clone();
        let ver = bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "rules_reorder",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            None,
            Some(format!("count={}", next_rules.len())),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok((ver, next_rules, persisted))
    }

    /// Atomically set or clear a single node's exclusive policy (Human-only, Anti-Self-Lockout, disk-first).
    pub async fn set_node_policy_with_context(
        &self,
        actor: &Actor,
        node_name: &str,
        policy: NodePolicy,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, String, NodePolicy, bool), GuardrailError> {
        self.enforce_human_rules_guard(actor, reason, ctx, "set_node_policy")
            .await?;
        let valid_name = validate_node_policy_name(node_name)?;
        let mut st = self.inner.write().await;
        for cond in policy.allow_only.iter().chain(policy.direct_bypass.iter()) {
            if let Some(loopback) = st.pins.conflicts_with_loopback(&cond.to_rule_expr()) {
                record_audit_with_context(
                    &mut st,
                    "node_policy_anti_self_lockout_reject",
                    ResponseCode::PinnedByAntiSelfLockout,
                    0,
                    actor,
                    reason,
                    None,
                    None,
                    Some(format!("node={valid_name},blocked_loopback={loopback}")),
                    MessageKey::ErrPinnedByAntiSelfLockout,
                    params(&[("target", &loopback)]),
                    ctx,
                );
                return Err(GuardrailError::pinned(&loopback));
            }
        }
        let mut next_policies = st.node_policies.clone();
        if policy.is_empty() {
            next_policies.remove(&valid_name);
        } else {
            if !next_policies.contains_key(&valid_name) && next_policies.len() >= MAX_NODE_POLICIES
            {
                return Err(GuardrailError::invalid_argument(
                    "node_policies",
                    &format!("node policy limit ({MAX_NODE_POLICIES}) reached"),
                ));
            }
            next_policies.insert(valid_name.clone(), policy.clone());
        }
        let persisted = if let Some(ref path) = st.rules_path {
            save_rules_document_atomic(path, &st.user_rules, &next_policies)
                .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
            true
        } else {
            false
        };
        let _ = preempt_ai_state(&mut st, actor, reason);
        st.node_policies = next_policies;
        let ver = bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "node_policy_set",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            None,
            Some(format!(
                "node={valid_name},mode={},allow_only={},direct_bypass={}",
                policy.mode_override.as_str(),
                policy.allow_only.len(),
                policy.direct_bypass.len()
            )),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok((ver, valid_name, policy, persisted))
    }

    /// Atomically remove a single node's exclusive policy (Human-only, idempotent, disk-first).
    pub async fn delete_node_policy_with_context(
        &self,
        actor: &Actor,
        node_name: &str,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, String, bool, bool), GuardrailError> {
        self.enforce_human_rules_guard(actor, reason, ctx, "delete_node_policy")
            .await?;
        let valid_name = validate_node_policy_name(node_name)?;
        let mut st = self.inner.write().await;
        let mut next_policies = st.node_policies.clone();
        let removed = next_policies.remove(&valid_name).is_some();
        let persisted = if let Some(ref path) = st.rules_path {
            save_rules_document_atomic(path, &st.user_rules, &next_policies)
                .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
            true
        } else {
            false
        };
        let _ = preempt_ai_state(&mut st, actor, reason);
        st.node_policies = next_policies;
        let ver = bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "node_policy_delete",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            Some(format!("node={valid_name}")),
            Some(format!("removed={removed}")),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok((ver, valid_name, removed, persisted))
    }

    /// Atomically replace the full `node_policies` map (Human-only, Anti-Self-Lockout, disk-first).
    pub async fn replace_node_policies_with_context(
        &self,
        actor: &Actor,
        policies: BTreeMap<String, NodePolicy>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, BTreeMap<String, NodePolicy>, bool), GuardrailError> {
        self.enforce_human_rules_guard(actor, reason, ctx, "replace_node_policies")
            .await?;
        if policies.len() > MAX_NODE_POLICIES {
            return Err(GuardrailError::invalid_argument(
                "node_policies",
                &format!("node policy limit ({MAX_NODE_POLICIES}) exceeded"),
            ));
        }
        let mut st = self.inner.write().await;
        let mut next_policies = BTreeMap::new();
        for (raw_name, policy) in policies {
            let valid_name = validate_node_policy_name(&raw_name)?;
            for cond in policy.allow_only.iter().chain(policy.direct_bypass.iter()) {
                if let Some(loopback) = st.pins.conflicts_with_loopback(&cond.to_rule_expr()) {
                    return Err(GuardrailError::pinned(&loopback));
                }
            }
            if !policy.is_empty() {
                next_policies.insert(valid_name, policy);
            }
        }
        let persisted = if let Some(ref path) = st.rules_path {
            save_rules_document_atomic(path, &st.user_rules, &next_policies)
                .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
            true
        } else {
            false
        };
        let _ = preempt_ai_state(&mut st, actor, reason);
        st.node_policies = next_policies.clone();
        let ver = bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "node_policies_replace",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            None,
            Some(format!("count={}", next_policies.len())),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok((ver, next_policies, persisted))
    }
}
