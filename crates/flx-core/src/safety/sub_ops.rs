//! Subscription group node removal (`sub.remove`) and precise subscription error constructors.

use std::collections::BTreeMap;

use flx_i18n::{MessageKey, ResponseCode, params, redact_sensitive};

use crate::config::{is_reserved_outbound_name, select_default_outbound_with_registry};
use crate::plane::PlaneContext;
use crate::routing::is_auto_policy_target;
use crate::safety::engine::ControlPlane;
use crate::safety::state::{
    persist_human_profile_candidate, preempt_ai_state, profile_baseline_for_human_mutation,
};
use crate::safety::{Actor, GuardrailError};

/// Outcome of removing nodes belonging to a subscription group (or ungrouped nodes when `group == ""`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupNodesRemovalOutcome {
    pub removed_names: Vec<String>,
    pub remaining_nodes_count: usize,
    pub selected_outbound: String,
    pub switched_outbound: bool,
}

impl GuardrailError {
    #[cold]
    #[inline(never)]
    pub fn not_found(resource: &str) -> Self {
        Self {
            code: ResponseCode::NotFound,
            message_key: MessageKey::ErrNotFound,
            params: params(&[("resource", resource)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: false,
            diagnostic: None,
        }
    }

    #[cold]
    #[inline(never)]
    pub fn conflict(detail: &str) -> Self {
        Self {
            code: ResponseCode::Conflict,
            message_key: MessageKey::ErrConflict,
            params: params(&[("detail", detail)]),
            next_action_key: Some(MessageKey::NextInspectAudit),
            retryable: true,
            diagnostic: Some(redact_sensitive(detail)),
        }
    }

    #[cold]
    #[inline(never)]
    pub fn invalid_theme(value: &str) -> Self {
        Self {
            code: ResponseCode::InvalidArgument,
            message_key: MessageKey::ErrInvalidTheme,
            params: params(&[("value", value)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: false,
            diagnostic: None,
        }
    }

    #[cold]
    #[inline(never)]
    pub fn invalid_locale(value: &str) -> Self {
        Self {
            code: ResponseCode::InvalidArgument,
            message_key: MessageKey::ErrInvalidLocale,
            params: params(&[("value", value)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: false,
            diagnostic: None,
        }
    }

    #[cold]
    #[inline(never)]
    pub fn tainted(action: &str, detail: &str) -> Self {
        Self {
            code: ResponseCode::Unauthorized,
            message_key: MessageKey::ErrUnauthorized,
            params: BTreeMap::new(),
            next_action_key: Some(MessageKey::NextUseIsolatedProxy),
            retryable: false,
            diagnostic: Some(redact_sensitive(&format!(
                "untrusted_external taint guard blocked {action}: {detail}"
            ))),
        }
    }

    #[cold]
    #[inline(never)]
    pub fn unauthorized(action: &str, detail: &str) -> Self {
        Self {
            code: ResponseCode::Unauthorized,
            message_key: MessageKey::ErrUnauthorized,
            params: BTreeMap::new(),
            next_action_key: Some(MessageKey::NextCheckToken),
            retryable: false,
            diagnostic: Some(redact_sensitive(&format!(
                "unauthorized action {action}: {detail}"
            ))),
        }
    }

    #[cold]
    #[inline(never)]
    pub fn sub_ssrf_blocked(host: &str, detail: &str) -> Self {
        Self {
            code: ResponseCode::InvalidArgument,
            message_key: MessageKey::ErrSubSsrfBlocked,
            params: params(&[("host", host)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: false,
            diagnostic: Some(redact_sensitive(detail)),
        }
    }

    #[cold]
    #[inline(never)]
    pub fn sub_dns_failed(host: &str, detail: &str) -> Self {
        Self {
            code: ResponseCode::InternalError,
            message_key: MessageKey::ErrSubDnsFailed,
            params: params(&[("host", host)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: true,
            diagnostic: Some(redact_sensitive(detail)),
        }
    }

    #[cold]
    #[inline(never)]
    pub fn sub_fetch_timeout(host: &str, detail: &str) -> Self {
        Self {
            code: ResponseCode::InternalError,
            message_key: MessageKey::ErrSubFetchTimeout,
            params: params(&[("host", host)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: true,
            diagnostic: Some(redact_sensitive(detail)),
        }
    }

    #[cold]
    #[inline(never)]
    pub fn sub_http_error(host: &str, status: u16) -> Self {
        let status_s = status.to_string();
        Self {
            code: ResponseCode::InternalError,
            message_key: MessageKey::ErrSubHttpError,
            params: params(&[("host", host), ("status", &status_s)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: status >= 500 || status == 429,
            diagnostic: Some(format!("subscription upstream returned HTTP {status}")),
        }
    }

    #[cold]
    #[inline(never)]
    pub fn sub_fetch_failed(host: &str, detail: &str) -> Self {
        Self {
            code: ResponseCode::InternalError,
            message_key: MessageKey::ErrSubFetchFailed,
            params: params(&[("host", host)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: true,
            diagnostic: Some(redact_sensitive(detail)),
        }
    }
}

impl ControlPlane {
    /// Remove all non-builtin nodes matching `group` (or ungrouped nodes when `group.is_empty()`),
    /// strictly Human-only with L-010 taint guard, safe fallback of `selected_outbound` to the
    /// first remaining real (non-placeholder) node or `"direct"`, and disk-first atomic persistence.
    pub async fn remove_group_nodes_with_context(
        &self,
        actor: &Actor,
        group: &str,
        remove_nodes: bool,
        reason: &str,
        ctx: &PlaneContext,
    ) -> Result<GroupNodesRemovalOutcome, GuardrailError> {
        if ctx.trust.is_untrusted() {
            return Err(self
                .reject_untrusted_action(
                    actor,
                    "sub.remove",
                    reason,
                    "untrusted_external cannot remove subscriptions or nodes",
                    ctx,
                )
                .await);
        }
        if !actor.is_human() {
            return Err(GuardrailError::unauthorized(
                "sub.remove",
                "subscription removal is strictly human-only; AI actors are forbidden",
            ));
        }

        let mut st = self.inner.write().await;
        if !remove_nodes {
            let _ = preempt_ai_state(&mut st, actor, reason);
            return Ok(GroupNodesRemovalOutcome {
                removed_names: Vec::new(),
                remaining_nodes_count: st.profile.nodes.len(),
                selected_outbound: st.profile.selected_outbound.clone(),
                switched_outbound: false,
            });
        }

        // L-006: Compute removal & fallback against the post-preemption baseline BEFORE mutating
        // `st` or preempting `pending_tx`, so disk write failure rolls back with zero split-brain
        // and disk success never locks in unconfirmed AI 2PC mode/outbound.
        let mut next = profile_baseline_for_human_mutation(&st);
        let mut removed_names = Vec::new();
        next.nodes.retain(|n| {
            if is_reserved_outbound_name(&n.name) {
                return true;
            }
            let matches = if group.is_empty() {
                n.group.as_deref().map(str::trim).unwrap_or("").is_empty()
            } else {
                n.group.as_deref() == Some(group)
            };
            if matches {
                removed_names.push(n.name.clone());
                false
            } else {
                true
            }
        });

        let prev_sel = next.selected_outbound.clone();
        let mut switched_outbound = false;
        if !is_reserved_outbound_name(&prev_sel)
            && !is_auto_policy_target(&prev_sel)
            && !next.nodes.iter().any(|n| n.name == prev_sel)
        {
            next.selected_outbound =
                select_default_outbound_with_registry(&next.nodes, &self.dialer_registry());
            switched_outbound = next.selected_outbound != prev_sel;
        }

        if !removed_names.is_empty() || switched_outbound {
            persist_human_profile_candidate(&st, &next)?;
        }
        let _ = preempt_ai_state(&mut st, actor, reason);
        let selected_outbound = next.selected_outbound.clone();
        let remaining_nodes_count = next.nodes.len();
        st.profile = next;

        Ok(GroupNodesRemovalOutcome {
            removed_names,
            remaining_nodes_count,
            selected_outbound,
            switched_outbound,
        })
    }
}
