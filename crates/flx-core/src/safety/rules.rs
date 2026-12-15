//! Independent user fine-grained rule management on `ControlPlane` with strict Human-only
//! enforcement (P1-2), Anti-Self-Lockout loopback/LLM guards, atomic rollback-safe `rules.json`
//! persistence (P2-3), and redacted audit logging.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;

use flx_i18n::{MessageKey, ResponseCode, params};

use crate::config::{LoadRecoveryMeta, OutboundNode, is_reserved_outbound_name};
use crate::plane::PlaneContext;
use crate::routing::{
    CompiledExpr, RouteQuery, RuleExpr, UserRouteRule, UserRuleCondition,
    load_user_rules_with_recovery, save_user_rules_atomic, validate_rule_outbound_target,
};
use crate::safety::engine::ControlPlane;
use crate::safety::state::{
    bump_version, persist_human_profile_candidate, preempt_ai_state,
    profile_baseline_for_human_mutation, record_audit_with_context,
};
use crate::safety::{Actor, AntiSelfLockoutPins, GuardrailError};

impl AntiSelfLockoutPins {
    /// Returns `true` if `query` targets `localhost`, `127.0.0.0/8`, or `::1/128` (P1-2).
    pub fn is_loopback_query(&self, query: &RouteQuery) -> bool {
        if let Some(ref domain) = query.domain {
            let norm = domain.trim().trim_matches('.').to_ascii_lowercase();
            if norm == "localhost" || norm.ends_with(".localhost") {
                return true;
            }
            if let Ok(ip) = norm.parse::<IpAddr>()
                && self.cidrs.iter().any(|c| c.contains(ip))
            {
                return true;
            }
        }
        if let Some(ip) = query.ip
            && self.cidrs.iter().any(|c| c.contains(ip))
        {
            return true;
        }
        false
    }

    /// Return the loopback target if `expr` matches `localhost`, `127.0.0.0/8`, or `::1/128`.
    pub fn conflicts_with_loopback(&self, expr: &RuleExpr) -> Option<String> {
        let compiled = CompiledExpr::compile(expr);
        let loopback_v4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let loopback_v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
        let mut ips = vec![loopback_v4, loopback_v6];
        self.collect_overlapping_cidr_ips(expr, &mut ips);
        if compiled.matches(&RouteQuery::new(Some("localhost".to_string()), None)) {
            return Some("localhost".to_string());
        }
        for ip in ips {
            let queries = [
                RouteQuery::new(None, Some(ip)),
                RouteQuery::new(Some("localhost".to_string()), Some(ip)),
            ];
            if queries.iter().any(|q| compiled.matches(q)) {
                return Some(match ip {
                    IpAddr::V4(_) => "127.0.0.0/8".to_string(),
                    IpAddr::V6(_) => "::1/128".to_string(),
                });
            }
        }
        None
    }
}

impl ControlPlane {
    /// Configure an independent persistence path (e.g. `rules.json`) and load any saved rules.
    pub async fn set_rules_path(&self, path: PathBuf) -> Result<usize, GuardrailError> {
        self.set_rules_path_with_recovery(path)
            .await
            .map(|(count, _)| count)
    }

    /// Configure `rules.json` path, load with RSI #09 `.bak` recovery & sanitization, and report metadata.
    pub async fn set_rules_path_with_recovery(
        &self,
        path: PathBuf,
    ) -> Result<(usize, LoadRecoveryMeta), GuardrailError> {
        let (loaded, meta) = load_user_rules_with_recovery(&path)
            .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
        let count = loaded.len();
        let mut st = self.inner.write().await;
        st.rules_path = Some(path);
        if !loaded.is_empty() {
            st.user_rules = loaded;
            bump_version(&mut st);
        }
        Ok((count, meta))
    }

    /// Return all persistent user fine-grained routing rules in evaluation order.
    pub async fn list_user_rules(&self) -> Vec<UserRouteRule> {
        self.inner.read().await.user_rules.clone()
    }

    /// Atomically upsert a user fine-grained rule (never touches subscription nodes).
    /// Enforces:
    /// - Strict Human-only authorization (P1-2: AI and `UntrustedExternal` rejected fail-closed)
    /// - Anti-Self-Lockout pin guard (loopback forbidden; `reject` on pinned LLM APIs forbidden)
    /// - Atomic disk-first persistence to `rules.json` before mutating in-memory state (P2-3).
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
                Some("rejected=ai_must_use_ephemeral_lease".to_string()),
                MessageKey::ErrUnauthorized,
                BTreeMap::new(),
                ctx,
            );
            return Err(GuardrailError::unauthorized(
                "rules.set",
                "persistent routing rules are strictly human-only; AI actors must use ephemeral lease.add",
            ));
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

        if canonical_outbound.eq_ignore_ascii_case("reject")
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

        let rule_id = match id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        {
            Some(explicit) => explicit,
            None => format!("rule_{}", st.next_seq),
        };
        let used_auto_seq = !st.user_rules.iter().any(|r| r.id == rule_id)
            && rule_id == format!("rule_{}", st.next_seq);

        let rule = UserRouteRule {
            id: rule_id.clone(),
            enabled,
            condition,
            outbound: canonical_outbound,
            note: note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        };

        // P2-3: Prepare candidate state and persist atomically BEFORE committing in-memory state.
        let mut next_rules = st.user_rules.clone();
        if let Some(existing) = next_rules.iter_mut().find(|r| r.id == rule_id) {
            *existing = rule.clone();
        } else {
            next_rules.push(rule.clone());
        }

        let persisted = if let Some(ref path) = st.rules_path {
            save_user_rules_atomic(path, &next_rules)
                .map_err(|e| GuardrailError::invalid_argument("rules_path", &e.to_string()))?;
            true
        } else {
            false
        };

        let _ = preempt_ai_state(&mut st, actor, reason);
        if used_auto_seq {
            st.next_seq += 1;
        }
        st.user_rules = next_rules;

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

    /// Atomically delete a persistent user rule by ID (strictly Human-only, disk-first atomic).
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
                Some("rejected=ai_cannot_delete_permanent_rules".to_string()),
                MessageKey::ErrUnauthorized,
                BTreeMap::new(),
                ctx,
            );
            return Err(GuardrailError::unauthorized(
                "rules.set",
                "deleting persistent routing rules is strictly human-only",
            ));
        }
        let trimmed = rule_id.trim();
        if trimmed.is_empty() {
            return Err(GuardrailError::invalid_argument(
                "id",
                "rule id cannot be empty",
            ));
        }

        let mut st = self.inner.write().await;
        let mut next_rules = st.user_rules.clone();
        let before = next_rules.len();
        next_rules.retain(|r| r.id != trimmed);
        if next_rules.len() == before {
            return Err(GuardrailError::not_found(trimmed));
        }
        let persisted = if let Some(ref path) = st.rules_path {
            save_user_rules_atomic(path, &next_rules)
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

    /// Replace all non-builtin nodes belonging to `group` with fresh nodes from `sub.refresh`,
    /// preserving all other groups and all independent `user_rules` (strictly Human-only).
    pub async fn replace_group_nodes_with_context(
        &self,
        actor: &Actor,
        group: &str,
        nodes: Vec<OutboundNode>,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<(usize, usize, usize), GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(actor, "sub.refresh", reason, "untrusted_external", ctx)
                .await);
        }
        if !actor.is_human() {
            return Err(GuardrailError::unauthorized(
                "sub.refresh",
                "subscription refresh is strictly human-only",
            ));
        }
        let mut st = self.inner.write().await;
        let mut next = profile_baseline_for_human_mutation(&st);
        let removed = next
            .nodes
            .iter()
            .filter(|n| !is_reserved_outbound_name(&n.name) && n.group.as_deref() == Some(group))
            .count();
        next.nodes
            .retain(|n| is_reserved_outbound_name(&n.name) || n.group.as_deref() != Some(group));
        let mut imported = 0usize;
        for mut node in nodes {
            if is_reserved_outbound_name(&node.name) {
                continue;
            }
            node.group = Some(group.to_string());
            node.last_rtt_ms = None;
            if let Some(existing) = next.nodes.iter_mut().find(|n| n.name == node.name) {
                *existing = node;
            } else {
                next.nodes.push(node);
            }
            imported += 1;
        }
        let sel = &next.selected_outbound;
        if !is_reserved_outbound_name(sel)
            && !crate::routing::is_auto_policy_target(sel)
            && !next.nodes.iter().any(|n| &n.name == sel)
        {
            next.selected_outbound = crate::config::select_safe_fallback_outbound(&next.nodes);
        }
        persist_human_profile_candidate(&st, &next)?;
        let _ = preempt_ai_state(&mut st, actor, reason);
        st.profile = next;
        Ok((imported, removed, st.profile.nodes.len()))
    }
}
