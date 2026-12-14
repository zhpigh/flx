//! Independent user fine-grained rule management on `ControlPlane` with Anti-Self-Lockout,
//! UntrustedExternal taint rejection, atomic `rules.json` persistence, and audit logging.

use std::collections::BTreeMap;
use std::path::PathBuf;

use flx_i18n::{MessageKey, ResponseCode, params};

use crate::plane::PlaneContext;
use crate::routing::{
    UserRouteRule, UserRuleCondition, load_user_rules, save_user_rules_atomic,
    validate_rule_outbound_target,
};
use crate::safety::engine::ControlPlane;
use crate::safety::state::{bump_version, preempt_ai_state, record_audit_with_context};
use crate::safety::{Actor, GuardrailError};

impl ControlPlane {
    /// Configure an independent persistence path (e.g. `rules.json`) and load any saved rules.
    pub async fn set_rules_path(&self, path: PathBuf) -> Result<usize, GuardrailError> {
        let loaded = load_user_rules(&path)
            .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
        let count = loaded.len();
        let mut st = self.inner.write().await;
        st.rules_path = Some(path);
        if !loaded.is_empty() {
            st.user_rules = loaded;
            bump_version(&mut st);
        }
        Ok(count)
    }

    /// Return all persistent user fine-grained routing rules in evaluation order.
    pub async fn list_user_rules(&self) -> Vec<UserRouteRule> {
        self.inner.read().await.user_rules.clone()
    }

    /// Atomically upsert a user fine-grained rule (never touches subscription nodes).
    /// Enforces:
    /// - `UntrustedExternal` fail-closed rejection (`UNAUTHORIZED`)
    /// - Anti-Self-Lockout pin guard (loopback forbidden for all; pinned endpoints forbidden for AI or `reject`)
    /// - Independent persistence to `rules.json` when `rules_path` is configured.
    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_user_rule_with_context(
        &self,
        actor: &Actor,
        id: Option<String>,
        condition: UserRuleCondition,
        outbound: &str,
        enabled: bool,
        note: Option<String>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, UserRouteRule, bool), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "rules.set",
                    reason,
                    "untrusted_external cannot mutate persistent routing rules",
                    ctx,
                )
                .await);
        }

        let canonical_outbound = validate_rule_outbound_target(outbound)?;
        let expr = condition.to_rule_expr();

        let mut st = self.inner.write().await;
        if let Some(loopback) = st.pins.conflicts_with_loopback(&expr) {
            record_audit_with_context(
                &mut st,
                "rules_anti_self_lockout_reject",
                ResponseCode::PinnedByAntiSelfLockout,
                0,
                actor,
                reason,
                None,
                None,
                Some(format!("blocked_loopback={loopback}")),
                MessageKey::ErrPinnedByAntiSelfLockout,
                params(&[("target", &loopback)]),
                ctx,
            );
            return Err(GuardrailError::pinned(&loopback));
        }

        let is_reject_target = canonical_outbound.eq_ignore_ascii_case("reject");
        if (actor.is_ai() || is_reject_target)
            && let Some(pinned) = st.pins.conflicts_with_expr(&expr)
        {
            record_audit_with_context(
                &mut st,
                "rules_anti_self_lockout_reject",
                ResponseCode::PinnedByAntiSelfLockout,
                0,
                actor,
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

        if actor.is_human() {
            let _ = preempt_ai_state(&mut st, actor, reason);
        }

        let rule_id = match id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        {
            Some(explicit) => explicit,
            None => {
                let seq = st.next_seq;
                st.next_seq += 1;
                format!("rule_{seq}")
            }
        };

        let rule = UserRouteRule {
            id: rule_id.clone(),
            enabled,
            condition,
            outbound: canonical_outbound,
            note: note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        };

        if let Some(existing) = st.user_rules.iter_mut().find(|r| r.id == rule_id) {
            *existing = rule.clone();
        } else {
            st.user_rules.push(rule.clone());
        }

        let persisted = if let Some(ref path) = st.rules_path {
            save_user_rules_atomic(path, &st.user_rules)
                .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
            true
        } else {
            false
        };

        let ver = bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "rules_upsert",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            None,
            Some(format!(
                "rule_id={},type={},outbound={},enabled={}",
                rule.id,
                rule.condition.kind_str(),
                rule.outbound,
                rule.enabled
            )),
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok((ver, rule, persisted))
    }

    /// Atomically delete a persistent user rule by ID.
    pub async fn delete_user_rule_with_context(
        &self,
        actor: &Actor,
        rule_id: &str,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(u64, bool), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "rules.set",
                    reason,
                    "untrusted_external cannot delete persistent routing rules",
                    ctx,
                )
                .await);
        }
        let trimmed = rule_id.trim();
        if trimmed.is_empty() {
            return Err(GuardrailError::invalid_argument(
                "id",
                "rule id cannot be empty",
            ));
        }

        let mut st = self.inner.write().await;
        let before = st.user_rules.len();
        st.user_rules.retain(|r| r.id != trimmed);
        if st.user_rules.len() == before {
            return Err(GuardrailError::not_found(trimmed));
        }
        let persisted = if let Some(ref path) = st.rules_path {
            save_user_rules_atomic(path, &st.user_rules)
                .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
            true
        } else {
            false
        };
        let ver = bump_version(&mut st);
        record_audit_with_context(
            &mut st,
            "rules_delete",
            ResponseCode::Ok,
            0,
            actor,
            reason,
            None,
            Some(format!("rule_id={trimmed}")),
            None,
            MessageKey::StatusConnected,
            BTreeMap::new(),
            ctx,
        );
        Ok((ver, persisted))
    }
}
