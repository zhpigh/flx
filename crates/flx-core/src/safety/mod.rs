pub mod engine;
pub mod ops;
pub(crate) mod state;
pub mod tx;

use std::collections::BTreeMap;
use std::net::IpAddr;

use flx_i18n::{MessageKey, ResponseCode, params, redact_sensitive};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::{EffectiveTheme, Profile, RoutingMode, ThemeMode};
use crate::routing::trie::IpCidr;
use crate::routing::{RouteRule, RuleExpr};

/// Identity initiating a control-plane action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "lowercase")]
pub enum Actor {
    Human(String),
    Ai(String),
}

impl Actor {
    pub fn actor_id(&self) -> String {
        match self {
            Self::Human(id) => format!("human:{id}"),
            Self::Ai(id) => format!("ai:{id}"),
        }
    }

    pub const fn is_human(&self) -> bool {
        matches!(self, Self::Human(_))
    }

    pub const fn is_ai(&self) -> bool {
        matches!(self, Self::Ai(_))
    }
}

/// Kernel guardrail error carrying machine-stable `ResponseCode` + i18n key/params.
#[derive(Debug, Clone, Error)]
#[error("{code:?}: {message_key:?}")]
pub struct GuardrailError {
    pub code: ResponseCode,
    pub message_key: MessageKey,
    pub params: BTreeMap<String, String>,
    pub next_action_key: Option<MessageKey>,
    pub retryable: bool,
    pub diagnostic: Option<String>,
}

impl GuardrailError {
    pub fn pinned(target: &str) -> Self {
        Self {
            code: ResponseCode::PinnedByAntiSelfLockout,
            message_key: MessageKey::ErrPinnedByAntiSelfLockout,
            params: params(&[("target", target)]),
            next_action_key: Some(MessageKey::NextUseIsolatedProxy),
            retryable: false,
            diagnostic: Some(format!("anti-self-lockout pin matched target={target}")),
        }
    }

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

    pub fn invalid_argument(field: &str, detail: &str) -> Self {
        Self {
            code: ResponseCode::InvalidArgument,
            message_key: MessageKey::ErrInvalidArgument,
            params: params(&[("field", field)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            retryable: false,
            diagnostic: Some(redact_sensitive(detail)),
        }
    }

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
}

/// Default Anti-Self-Lockout pin registry protecting loopback, local control plane, and LLM APIs.
#[derive(Debug, Clone)]
pub struct AntiSelfLockoutPins {
    domains: Vec<String>,
    cidrs: Vec<IpCidr>,
}

impl Default for AntiSelfLockoutPins {
    fn default() -> Self {
        let domains = [
            "localhost",
            "api.openai.com",
            "api.anthropic.com",
            "generativelanguage.googleapis.com",
            "api.deepseek.com",
            "api.x.ai",
            "openrouter.ai",
            "api.groq.com",
            "bedrock-runtime.amazonaws.com",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let cidrs = ["127.0.0.0/8", "::1/128"]
            .into_iter()
            .filter_map(IpCidr::parse)
            .collect();

        Self { domains, cidrs }
    }
}

impl AntiSelfLockoutPins {
    /// Return the pinned endpoint name if `expr` would capture or override a protected channel.
    pub fn conflicts_with_expr(&self, expr: &RuleExpr) -> Option<String> {
        match expr {
            RuleExpr::DomainExact(d) => {
                let norm = d.trim().trim_matches('.').to_ascii_lowercase();
                self.domains.iter().find(|p| **p == norm).cloned()
            }
            RuleExpr::DomainSuffix(s) => {
                let norm = s.trim().trim_matches('.').to_ascii_lowercase();
                self.domains
                    .iter()
                    .find(|p| **p == norm || p.ends_with(&format!(".{norm}")))
                    .cloned()
            }
            RuleExpr::DomainKeyword(kw) => {
                let norm = kw.trim().to_ascii_lowercase();
                if norm.is_empty() {
                    return None;
                }
                self.domains.iter().find(|p| p.contains(&norm)).cloned()
            }
            RuleExpr::IpCidr(c) => {
                let parsed = IpCidr::parse(c)?;
                // Check if proposed CIDR overlaps loopback/pinned CIDRs
                let loopback_v4: IpAddr = "127.0.0.1".parse().ok()?;
                let loopback_v6: IpAddr = "::1".parse().ok()?;
                if parsed.contains(loopback_v4) {
                    return Some("127.0.0.0/8".to_string());
                }
                if parsed.contains(loopback_v6) {
                    return Some("::1/128".to_string());
                }
                if let Some(net4) = parsed.network_v4()
                    && self.cidrs.iter().any(|p| p.contains(IpAddr::V4(net4)))
                {
                    return Some("127.0.0.0/8".to_string());
                }
                if let Some(net6) = parsed.network_v6()
                    && self.cidrs.iter().any(|p| p.contains(IpAddr::V6(net6)))
                {
                    return Some("::1/128".to_string());
                }
                None
            }
            RuleExpr::And(items) | RuleExpr::Or(items) => {
                items.iter().find_map(|e| self.conflicts_with_expr(e))
            }
            RuleExpr::Not(inner) => self.conflicts_with_expr(inner),
        }
    }

    /// Check whether a concrete host/IP belongs to the Anti-Self-Lockout pin set.
    pub fn is_pinned_host(&self, host: &str) -> bool {
        let norm = host.trim().trim_matches('.').to_ascii_lowercase();
        if self.domains.contains(&norm) {
            return true;
        }
        if let Ok(ip) = norm.parse::<IpAddr>() {
            return self.cidrs.iter().any(|c| c.contains(ip));
        }
        false
    }
}

/// Immutable configuration snapshot used for 2PC rollback and manual rollback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub snapshot_id: String,
    pub state_version: u64,
    pub created_at_ms: u64,
    pub mode: RoutingMode,
    pub selected_outbound: String,
    pub profile: Profile,
}

/// Ephemeral TTL-scoped rule lease (never mutates permanent human profile).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TempRuleLease {
    pub lease_id: String,
    pub rule: RouteRule,
    pub actor_id: String,
    pub reason: String,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Pending 2PC high-impact transaction protected by an async Dead-Man's Switch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingTransaction {
    pub tx_id: String,
    pub snapshot_id: String,
    pub actor_id: String,
    pub reason: String,
    pub deadline_ms: u64,
    pub proposed_mode: RoutingMode,
    pub proposed_outbound: String,
}

/// Structured, secret-redacted stage audit record with monotonic `state_version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub seq: u64,
    pub state_version: u64,
    pub timestamp_ms: u64,
    pub stage: String,
    pub code: ResponseCode,
    pub elapsed_ms: u64,
    pub actor_id: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    pub message_key: MessageKey,
    pub params: BTreeMap<String, String>,
}

/// Read-only status view returned by the control plane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusView {
    pub state_version: u64,
    pub mode: RoutingMode,
    pub selected_outbound: String,
    pub theme: ThemeMode,
    pub effective_theme: EffectiveTheme,
    pub locale: String,
    pub active_locale: String,
    pub fake_ip: bool,
    pub sniffing: bool,
    pub kill_switch: bool,
    pub node_count: usize,
    pub active_leases: usize,
    pub active_isolated_proxies: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_tx: Option<PendingTransaction>,
}
