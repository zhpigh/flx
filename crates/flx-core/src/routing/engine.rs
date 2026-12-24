//! Compiled 4-layer zero-regex routing engine (`RoutingEngine`) and selective invalidation.
//!
//! Resolution precedence:
//! - Layer 0: Anti-Self-Lockout protection (loopback unconditional direct; pinned LLM immunity)
//! - Layer 1: Per-Node Policy (`direct_bypass` / `allow_only` / `mode_override` on active node)
//! - Layer 2: User fine-grained rules in user-defined priority order (+ ephemeral leases)
//! - Layer 3: Global default base (`builtin:sensitive_direct` / `builtin:china_direct` / mode / default)

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use crate::config::RoutingMode;
use crate::routing::compiled_expr::CompiledExpr;
use crate::routing::geosite::GeoPackSnapshot;
use crate::routing::node_policy::{MatchedLayer, NodePolicy, NodePolicyMode};
use crate::routing::{ActiveConnection, RouteDecision, RouteQuery, RouteRule};
use crate::safety::AntiSelfLockoutPins;

fn default_geo_pack_arc() -> Arc<GeoPackSnapshot> {
    static BUILTIN: OnceLock<Arc<GeoPackSnapshot>> = OnceLock::new();
    Arc::clone(BUILTIN.get_or_init(|| Arc::new(GeoPackSnapshot::builtin())))
}

#[derive(Debug, Clone)]
struct CompiledRule {
    id: String,
    expr: CompiledExpr,
    outbound: String,
    is_ai_overlay: bool,
    layer: MatchedLayer,
}

#[derive(Debug, Clone)]
struct CompiledNodePolicy {
    mode_override: NodePolicyMode,
    allow_only: Vec<CompiledExpr>,
    direct_bypass: Vec<CompiledExpr>,
}

impl CompiledNodePolicy {
    fn compile(policy: &NodePolicy) -> Self {
        Self {
            mode_override: policy.mode_override,
            allow_only: policy
                .allow_only
                .iter()
                .map(|c| CompiledExpr::compile(&c.to_rule_expr()))
                .collect(),
            direct_bypass: policy
                .direct_bypass
                .iter()
                .map(|c| CompiledExpr::compile(&c.to_rule_expr()))
                .collect(),
        }
    }

    fn would_intervene(&self, mode: RoutingMode, query: &RouteQuery) -> bool {
        if self.direct_bypass.iter().any(|e| e.matches(query)) {
            return true;
        }
        if !self.allow_only.is_empty() && !self.allow_only.iter().any(|e| e.matches(query)) {
            return true;
        }
        matches!(
            (mode, self.mode_override),
            (RoutingMode::Rule, NodePolicyMode::ForceGlobal)
                | (RoutingMode::Global, NodePolicyMode::RuleOnly)
        )
    }
}

/// Compiled 4-layer rule engine evaluating Anti-Self-Lockout, Per-Node Policies,
/// Fine-Grained User Rules, and Global Default Base (`Rule`, `Global`, `Direct`).
#[derive(Debug, Clone)]
pub struct RoutingEngine {
    rules: Vec<CompiledRule>,
    node_policies: Vec<(String, CompiledNodePolicy)>,
    default_outbound: String,
    pins: AntiSelfLockoutPins,
    geo_pack: Arc<GeoPackSnapshot>,
}

impl RoutingEngine {
    /// Compile permanent profile rules into an immutable fast-path engine.
    pub fn compile(rules: &[RouteRule], default_outbound: impl Into<String>) -> Self {
        Self::compile_with_policies(&[], rules, &BTreeMap::new(), default_outbound)
    }

    /// Compile ephemeral AI overlay rules ahead of permanent rules.
    /// Defense-in-depth: AI overlay rules are never permitted to match pinned anti-self-lockout targets.
    pub fn compile_with_overlay(
        ai_overlay_rules: &[RouteRule],
        base_rules: &[RouteRule],
        default_outbound: impl Into<String>,
    ) -> Self {
        Self::compile_with_policies(
            ai_overlay_rules,
            base_rules,
            &BTreeMap::new(),
            default_outbound,
        )
    }

    /// Compile all 4 layers: AI overlay leases, user/base/builtin rules, and per-node policies.
    pub fn compile_with_policies(
        ai_overlay_rules: &[RouteRule],
        base_rules: &[RouteRule],
        node_policies: &BTreeMap<String, NodePolicy>,
        default_outbound: impl Into<String>,
    ) -> Self {
        let mut compiled = Vec::with_capacity(ai_overlay_rules.len() + base_rules.len());
        for r in ai_overlay_rules {
            compiled.push(CompiledRule {
                id: r.id.clone(),
                expr: CompiledExpr::compile(&r.expr),
                outbound: r.outbound.clone(),
                is_ai_overlay: true,
                layer: MatchedLayer::UserRule,
            });
        }
        for r in base_rules {
            let layer = if r.id.starts_with("builtin:") {
                MatchedLayer::GlobalDefault
            } else {
                MatchedLayer::UserRule
            };
            compiled.push(CompiledRule {
                id: r.id.clone(),
                expr: CompiledExpr::compile(&r.expr),
                outbound: r.outbound.clone(),
                is_ai_overlay: false,
                layer,
            });
        }
        let compiled_policies = node_policies
            .iter()
            .filter(|(_, p)| !p.is_empty())
            .map(|(k, p)| (k.clone(), CompiledNodePolicy::compile(p)))
            .collect();
        Self {
            rules: compiled,
            node_policies: compiled_policies,
            default_outbound: default_outbound.into(),
            pins: AntiSelfLockoutPins::default(),
            geo_pack: default_geo_pack_arc(),
        }
    }

    /// Attach a verified hot-reloadable `GeoPackSnapshot` for `GeoIp` / `GeoSite` matching.
    pub fn with_geo_pack(mut self, geo_pack: Arc<GeoPackSnapshot>) -> Self {
        self.geo_pack = geo_pack;
        self
    }

    /// Inspect the active `GeoPackSnapshot` bound to this compiled engine.
    pub fn geo_pack(&self) -> &Arc<GeoPackSnapshot> {
        &self.geo_pack
    }

    /// Resolve target outbound strictly across the 4-layer decision chain:
    /// Layer 0 (Anti-Self-Lockout) -> Layer 1 (Per-Node Policy) -> Layer 2 (User Rules) -> Layer 3 (Global Default).
    pub fn resolve(
        &self,
        mode: RoutingMode,
        primary_outbound: &str,
        query: &RouteQuery,
    ) -> RouteDecision {
        // Layer 0a: Unconditional loopback immunity ahead of all policies, rules, and modes.
        if self.pins.is_loopback_query(query) {
            return RouteDecision {
                outbound: "direct".to_string(),
                matched_rule: "pinned:loopback".to_string(),
                matched_layer: MatchedLayer::AntiSelfLockout,
            };
        }

        let query_pinned = self.pins.is_pinned_query(query);
        let node_policy = self
            .node_policies
            .iter()
            .find(|(k, _)| k == primary_outbound)
            .map(|(_, p)| p);
        let pinned_shielded_node_policy = query_pinned
            && mode != RoutingMode::Direct
            && node_policy.is_some_and(|p| p.would_intervene(mode, query));

        let policy_mode = if query_pinned {
            None
        } else {
            node_policy.map(|p| p.mode_override)
        };
        let effective_mode = match (mode, policy_mode) {
            (RoutingMode::Direct, _) => RoutingMode::Direct,
            (_, Some(NodePolicyMode::ForceGlobal)) => RoutingMode::Global,
            (_, Some(NodePolicyMode::RuleOnly)) => RoutingMode::Rule,
            (m, _) => m,
        };

        if effective_mode == RoutingMode::Direct {
            return RouteDecision {
                outbound: "direct".to_string(),
                matched_rule: "mode:direct".to_string(),
                matched_layer: MatchedLayer::GlobalDefault,
            };
        }

        // Layer 1: Per-Node Policy (`direct_bypass` & `allow_only` on the active node).
        // Layer 0 guarantees pinned LLM channels are never overridden by Per-Node Policies.
        let mut allow_only_active = false;
        if !query_pinned && let Some(policy) = node_policy {
            for (idx, expr) in policy.direct_bypass.iter().enumerate() {
                if expr.matches(query) {
                    return RouteDecision {
                        outbound: "direct".to_string(),
                        matched_rule: format!("node_policy:{primary_outbound}:direct_bypass:{idx}"),
                        matched_layer: MatchedLayer::NodePolicy,
                    };
                }
            }
            if !policy.allow_only.is_empty() {
                for (idx, expr) in policy.allow_only.iter().enumerate() {
                    if expr.matches(query) {
                        return RouteDecision {
                            outbound: primary_outbound.to_string(),
                            matched_rule: format!(
                                "node_policy:{primary_outbound}:allow_only:{idx}"
                            ),
                            matched_layer: MatchedLayer::NodePolicy,
                        };
                    }
                }
                allow_only_active = true;
            }
        }

        if effective_mode == RoutingMode::Global {
            if allow_only_active {
                return RouteDecision {
                    outbound: "direct".to_string(),
                    matched_rule: format!("node_policy:{primary_outbound}:allow_only_fallback"),
                    matched_layer: MatchedLayer::NodePolicy,
                };
            }
            if mode != RoutingMode::Global && !query_pinned {
                return RouteDecision {
                    outbound: primary_outbound.to_string(),
                    matched_rule: format!("node_policy:{primary_outbound}:force_global"),
                    matched_layer: MatchedLayer::NodePolicy,
                };
            }
            return RouteDecision {
                outbound: primary_outbound.to_string(),
                matched_rule: "mode:global".to_string(),
                matched_layer: MatchedLayer::GlobalDefault,
            };
        }

        // Layer 2 (User Rules in priority order) -> Layer 3 (builtin sensitive_direct / china_direct).
        let mut suppressed_pinned_rule = pinned_shielded_node_policy;
        for rule in &self.rules {
            if query_pinned
                && (rule.is_ai_overlay
                    || rule.outbound.eq_ignore_ascii_case("reject")
                    || rule.outbound.eq_ignore_ascii_case("block"))
            {
                if rule.expr.matches_with_geo(query, Some(&self.geo_pack)) {
                    suppressed_pinned_rule = true;
                }
                continue;
            }
            if rule.expr.matches_with_geo(query, Some(&self.geo_pack)) {
                if allow_only_active && rule.outbound == primary_outbound {
                    return RouteDecision {
                        outbound: "direct".to_string(),
                        matched_rule: format!("node_policy:{primary_outbound}:allow_only_fallback"),
                        matched_layer: MatchedLayer::NodePolicy,
                    };
                }
                return RouteDecision {
                    outbound: rule.outbound.clone(),
                    matched_rule: rule.id.clone(),
                    matched_layer: rule.layer,
                };
            }
        }

        if allow_only_active {
            return RouteDecision {
                outbound: "direct".to_string(),
                matched_rule: format!("node_policy:{primary_outbound}:allow_only_fallback"),
                matched_layer: MatchedLayer::NodePolicy,
            };
        }

        if suppressed_pinned_rule {
            let safe_outbound = if self.default_outbound.eq_ignore_ascii_case("reject")
                || self.default_outbound.eq_ignore_ascii_case("block")
            {
                "direct".to_string()
            } else {
                self.default_outbound.clone()
            };
            return RouteDecision {
                outbound: safe_outbound,
                matched_rule: "pinned:llm_guard".to_string(),
                matched_layer: MatchedLayer::AntiSelfLockout,
            };
        }

        // Layer 3: Global default outbound.
        RouteDecision {
            outbound: self.default_outbound.clone(),
            matched_rule: "default".to_string(),
            matched_layer: MatchedLayer::GlobalDefault,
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
