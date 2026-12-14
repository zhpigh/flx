pub mod engine;
pub mod ops;
pub mod rules;
pub(crate) mod state;
pub mod taint;
pub mod taint_guards;
pub mod tx;

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use flx_i18n::{MessageKey, ResponseCode, params, redact_sensitive};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::{EffectiveTheme, Profile, RoutingMode, ThemeMode};
use crate::plane::{ClientPlane, QosClass, TrustLevel};
use crate::routing::trie::IpCidr;
use crate::routing::{CompiledExpr, RouteQuery, RouteRule, RuleExpr};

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
    /// Return the pinned endpoint name if `expr` could match any protected domain or loopback IP
    /// under any boolean combinator (`Not`, `And`, `Or`, CIDR overlap).
    pub fn conflicts_with_expr(&self, expr: &RuleExpr) -> Option<String> {
        let compiled = CompiledExpr::compile(expr);
        let sample_v4 = IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1));
        let sample_v6 = IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111));
        let loopback_v4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let loopback_v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);

        // 1. Evaluate compiled expression against every pinned domain
        for domain in &self.domains {
            let queries = [
                RouteQuery::new(Some(domain.clone()), None),
                RouteQuery::new(Some(domain.clone()), Some(sample_v4)),
                RouteQuery::new(Some(domain.clone()), Some(sample_v6)),
            ];
            if queries.iter().any(|q| compiled.matches(q)) {
                return Some(domain.clone());
            }
        }

        // 2. Evaluate against loopback IPs and any CIDR sub-prefix overlapping 127.0.0.0/8 or ::1/128
        let mut pinned_ips = vec![loopback_v4, loopback_v6];
        self.collect_overlapping_cidr_ips(expr, &mut pinned_ips);

        for ip in pinned_ips {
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

    fn collect_overlapping_cidr_ips(&self, expr: &RuleExpr, out: &mut Vec<IpAddr>) {
        match expr {
            RuleExpr::IpCidr(raw) => {
                if let Some(parsed) = IpCidr::parse(raw) {
                    if let Some(net4) = parsed.network_v4() {
                        let ip = IpAddr::V4(net4);
                        if self.cidrs.iter().any(|p| p.contains(ip)) && !out.contains(&ip) {
                            out.push(ip);
                        }
                    }
                    if let Some(net6) = parsed.network_v6() {
                        let ip = IpAddr::V6(net6);
                        if self.cidrs.iter().any(|p| p.contains(ip)) && !out.contains(&ip) {
                            out.push(ip);
                        }
                    }
                }
            }
            RuleExpr::And(items) | RuleExpr::Or(items) => {
                for item in items {
                    self.collect_overlapping_cidr_ips(item, out);
                }
            }
            RuleExpr::Not(inner) => self.collect_overlapping_cidr_ips(inner, out),
            RuleExpr::DomainExact(_)
            | RuleExpr::DomainSuffix(_)
            | RuleExpr::DomainKeyword(_)
            | RuleExpr::ServicePack(_)
            | RuleExpr::AppProcess { .. } => {}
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

    /// Check whether a routing query targets any pinned domain or loopback IP.
    pub fn is_pinned_query(&self, query: &RouteQuery) -> bool {
        if let Some(ref domain) = query.domain
            && self.is_pinned_host(domain)
        {
            return true;
        }
        if let Some(ip) = query.ip
            && self.cidrs.iter().any(|c| c.contains(ip))
        {
            return true;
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
    #[serde(default)]
    pub client_plane: ClientPlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qos_class: Option<QosClass>,
    #[serde(default)]
    pub trust: TrustLevel,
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
    #[serde(default)]
    pub client_plane: ClientPlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qos_class: Option<QosClass>,
    #[serde(default)]
    pub trust: TrustLevel,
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
