pub mod trie;

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::config::RoutingMode;
use crate::plane::{ClientPlane, QosClass, TrustLevel};
use crate::routing::trie::{DomainSuffixTrie, IpCidr};
use crate::safety::AntiSelfLockoutPins;

/// Declarative routing matcher supporting domains, IPv4/IPv6 CIDRs, and boolean combinators.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum RuleExpr {
    DomainExact(String),
    DomainSuffix(String),
    DomainKeyword(String),
    IpCidr(String),
    And(Vec<RuleExpr>),
    Or(Vec<RuleExpr>),
    Not(Box<RuleExpr>),
}

/// Named routing rule mapping a matcher expression to a target outbound name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteRule {
    pub id: String,
    pub expr: RuleExpr,
    pub outbound: String,
}

/// Request metadata evaluated by the compiled routing engine.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RouteQuery {
    pub domain: Option<String>,
    pub ip: Option<IpAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_plane: Option<ClientPlane>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qos_class: Option<QosClass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<TrustLevel>,
}

impl RouteQuery {
    pub fn new(domain: Option<String>, ip: Option<IpAddr>) -> Self {
        Self {
            domain,
            ip,
            ..Self::default()
        }
    }
}

/// Decision produced by the routing engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteDecision {
    pub outbound: String,
    pub matched_rule: String,
}

/// Active connection descriptor used for selective invalidation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveConnection {
    pub conn_id: String,
    pub query: RouteQuery,
    pub current_outbound: String,
}

#[derive(Debug, Clone)]
pub(crate) enum CompiledExpr {
    DomainExact(String),
    DomainSuffix(DomainSuffixTrie),
    DomainKeyword(String),
    IpCidr(IpCidr),
    And(Vec<CompiledExpr>),
    Or(Vec<CompiledExpr>),
    Not(Box<CompiledExpr>),
    Never,
}

impl CompiledExpr {
    pub(crate) fn compile(expr: &RuleExpr) -> Self {
        match expr {
            RuleExpr::DomainExact(d) => {
                Self::DomainExact(d.trim().trim_matches('.').to_ascii_lowercase())
            }
            RuleExpr::DomainSuffix(s) => {
                let mut trie = DomainSuffixTrie::default();
                trie.insert(s);
                Self::DomainSuffix(trie)
            }
            RuleExpr::DomainKeyword(k) => Self::DomainKeyword(k.trim().to_ascii_lowercase()),
            RuleExpr::IpCidr(c) => IpCidr::parse(c).map(Self::IpCidr).unwrap_or(Self::Never),
            RuleExpr::And(items) => Self::And(items.iter().map(Self::compile).collect()),
            RuleExpr::Or(items) => Self::Or(items.iter().map(Self::compile).collect()),
            RuleExpr::Not(inner) => Self::Not(Box::new(Self::compile(inner))),
        }
    }

    pub(crate) fn matches(&self, query: &RouteQuery) -> bool {
        match self {
            Self::DomainExact(expected) => query
                .domain
                .as_deref()
                .is_some_and(|d| d.trim().trim_matches('.').eq_ignore_ascii_case(expected)),
            Self::DomainSuffix(trie) => query.domain.as_deref().is_some_and(|d| trie.matches(d)),
            Self::DomainKeyword(kw) => query
                .domain
                .as_deref()
                .is_some_and(|d| !kw.is_empty() && d.to_ascii_lowercase().contains(kw)),
            Self::IpCidr(cidr) => query.ip.is_some_and(|ip| cidr.contains(ip)),
            Self::And(items) => !items.is_empty() && items.iter().all(|e| e.matches(query)),
            Self::Or(items) => items.iter().any(|e| e.matches(query)),
            Self::Not(inner) => !inner.matches(query),
            Self::Never => false,
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledRule {
    id: String,
    expr: CompiledExpr,
    outbound: String,
    is_ai_overlay: bool,
}

/// Compiled rule engine evaluating `Rule`, `Global`, and `Direct` modes cleanly.
#[derive(Debug, Clone)]
pub struct RoutingEngine {
    rules: Vec<CompiledRule>,
    default_outbound: String,
    pins: AntiSelfLockoutPins,
}

impl RoutingEngine {
    /// Compile permanent profile rules into an immutable fast-path engine.
    pub fn compile(rules: &[RouteRule], default_outbound: impl Into<String>) -> Self {
        Self::compile_with_overlay(&[], rules, default_outbound)
    }

    /// Compile ephemeral AI overlay rules ahead of permanent rules.
    /// Defense-in-depth: AI overlay rules are never permitted to match pinned anti-self-lockout targets.
    pub fn compile_with_overlay(
        ai_overlay_rules: &[RouteRule],
        base_rules: &[RouteRule],
        default_outbound: impl Into<String>,
    ) -> Self {
        let mut compiled = Vec::with_capacity(ai_overlay_rules.len() + base_rules.len());
        for r in ai_overlay_rules {
            compiled.push(CompiledRule {
                id: r.id.clone(),
                expr: CompiledExpr::compile(&r.expr),
                outbound: r.outbound.clone(),
                is_ai_overlay: true,
            });
        }
        for r in base_rules {
            compiled.push(CompiledRule {
                id: r.id.clone(),
                expr: CompiledExpr::compile(&r.expr),
                outbound: r.outbound.clone(),
                is_ai_overlay: false,
            });
        }
        Self {
            rules: compiled,
            default_outbound: default_outbound.into(),
            pins: AntiSelfLockoutPins::default(),
        }
    }

    /// Resolve target outbound given mode, primary proxy outbound, and query.
    pub fn resolve(
        &self,
        mode: RoutingMode,
        primary_outbound: &str,
        query: &RouteQuery,
    ) -> RouteDecision {
        match mode {
            RoutingMode::Direct => RouteDecision {
                outbound: "direct".to_string(),
                matched_rule: "mode:direct".to_string(),
            },
            RoutingMode::Global => RouteDecision {
                outbound: primary_outbound.to_string(),
                matched_rule: "mode:global".to_string(),
            },
            RoutingMode::Rule => {
                let query_pinned = self.pins.is_pinned_query(query);
                for rule in &self.rules {
                    if rule.is_ai_overlay && query_pinned {
                        continue;
                    }
                    if rule.expr.matches(query) {
                        return RouteDecision {
                            outbound: rule.outbound.clone(),
                            matched_rule: rule.id.clone(),
                        };
                    }
                }
                RouteDecision {
                    outbound: self.default_outbound.clone(),
                    matched_rule: "default".to_string(),
                }
            }
        }
    }
}

/// Selective connection invalidation calculator.
///
/// Compares each active connection's current outbound against the newly resolved routing decision
/// and returns ONLY connection IDs whose outbound actually changed (preserving unaffected calls/streams).
pub fn compute_invalidated_connections(
    active: &[ActiveConnection],
    new_engine: &RoutingEngine,
    new_mode: RoutingMode,
    new_primary_outbound: &str,
) -> Vec<String> {
    active
        .iter()
        .filter_map(|conn| {
            let next = new_engine.resolve(new_mode, new_primary_outbound, &conn.query);
            if next.outbound != conn.current_outbound {
                Some(conn.conn_id.clone())
            } else {
                None
            }
        })
        .collect()
}
