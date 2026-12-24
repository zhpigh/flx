pub mod adaptive;
pub mod adaptive_region;
mod adaptive_score;
pub mod auto_evolve;
mod auto_evolve_persist;
mod auto_evolve_select;
#[cfg(test)]
mod auto_evolve_tests;
mod auto_evolve_types;
pub mod auto_quarantine;
pub(crate) mod compiled_expr;
pub mod conflict_diag;
mod conflict_diag_rules;
mod conflict_diag_targets;
pub mod endpoint;
pub mod engine;
pub mod failover;
pub mod flow_diag;
mod flow_diag_types;
pub mod geo_update;
pub mod geosite;
mod geosite_io;
pub mod hot_reload;
pub mod multi_exit_planner;
mod multi_exit_types;
pub mod node_policy;
pub mod outbound_group;
mod outbound_group_types;
pub mod process;
pub mod protocol_ladder;
mod protocol_ladder_select;
mod protocol_ladder_types;
pub mod proxy_group;
pub mod region;
pub mod region_detect;
pub mod rule_draft;
pub mod rules_dto;
pub mod rules_persist;
pub mod rules_store;
pub mod rulesets;
mod serde_strict;
pub mod service_packs;
pub mod trie;
pub mod wifi_guard;
pub mod wifi_guard_persist;

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::plane::{ClientPlane, QosClass, TrustLevel};

pub use adaptive::{
    AdaptiveNodeScorer, AdaptiveScorerConfig, CircuitState, CircuitStateKind,
    MAX_ADAPTIVE_TRACKED_NODES, MAX_AUTO_FAILOVER_HOPS, NodeHealthSnapshot,
};
pub use adaptive_region::{
    build_region_member_groups, list_region_groups_adaptive, resolve_policy_target_adaptive,
    resolve_policy_target_adaptive_with_incumbent, select_best_outbound_adaptive,
};
pub use auto_evolve::{
    AutoEvolveCandidate, AutoEvolveConfig, AutoEvolveObservation, AutoEvolveObserveOutcome,
    AutoEvolvePreferenceView, AutoEvolveRouteDecision, AutoEvolveRoutingEngine,
    AutoEvolveStatusView, DEFAULT_EVOLVE_BASE_COOLDOWN_MS, DEFAULT_EVOLVE_HYSTERESIS_MARGIN,
    DEFAULT_EVOLVE_LOSS_FAILOVER_BPS, DEFAULT_EVOLVE_MAX_COOLDOWN_MS, DEFAULT_EVOLVE_RST_THRESHOLD,
    DEFAULT_EVOLVE_SWITCH_COOLDOWN_MS, MAX_AUTO_EVOLVE_EXITS_PER_TARGET, MAX_AUTO_EVOLVE_LOSS_BPS,
    MAX_AUTO_EVOLVE_RST_COUNT, MAX_AUTO_EVOLVE_TARGETS, MAX_AUTO_EVOLVE_TTFB_MS,
    compute_auto_evolve_score, load_auto_evolve_with_recovery, normalize_evolve_target,
    parse_protocol_tier, save_auto_evolve_atomic,
};
pub use auto_quarantine::{
    AutoQuarantineConfig, DEFAULT_QUARANTINE_BASE_COOLDOWN, DEFAULT_QUARANTINE_FAILURE_THRESHOLD,
    DEFAULT_QUARANTINE_MAX_COOLDOWN, DEFAULT_QUARANTINE_MAX_JITTER_MS,
    MultiSubscriptionHealthSummary, QuarantineReason, SubscriptionGroupHealth,
    summarize_subscription_health_at, summarize_subscription_health_with_registry_at,
};
pub(crate) use compiled_expr::CompiledExpr;
pub use conflict_diag::{
    ConflictDiagnosticsSummary, ConflictSeverity, RuleAndSubDiagnostics,
    RuleAndSubDiagnosticsReport, RuleConflictItem, RuleConflictKind, SubscriptionConflictItem,
    SubscriptionConflictKind,
};
pub use endpoint::{
    MAX_PATH_PREFIX_LEN, MAX_PROCESS_NAME_LEN, ParsedTargetEndpoint, format_api_endpoint_summary,
    host_matches_exact, parse_target_endpoint, path_prefix_matches, validate_api_endpoint,
    validate_path_prefix, validate_process_name, validate_target_host,
};
pub use engine::{RoutingEngine, compute_invalidated_connections};
pub use failover::{
    DEFAULT_FAILOVER_COOLDOWN_MS, DEFAULT_FAILOVER_FAILURE_THRESHOLD, DEFAULT_FAILOVER_GROUP,
    EwmaAutoFailoverEngine, FailoverConfig, FailoverEvalInput, FailoverEvalOutcome,
    FailoverNodeMetric, FailoverStatusView, FailoverSwitchRecord, GroupFailoverStatusView,
    MAX_FAILOVER_COOLDOWN_MS, MAX_FAILOVER_FAILURE_THRESHOLD, MAX_FAILOVER_GROUPS,
    MIN_FAILOVER_COOLDOWN_MS, MIN_FAILOVER_FAILURE_THRESHOLD,
};
pub use geo_update::{
    DEFAULT_GEO_UPDATE_INTERVAL_SECS, GeoAutoUpdateConfig, GeoAutoUpdatePolicy,
    GeoAutoUpdateReport, GeoUpdateOutcome, MAX_GEO_UPDATE_INTERVAL_SECS,
    MIN_GEO_UPDATE_INTERVAL_SECS,
};
pub use geosite::{
    GeoPackSnapshot, GeoPackSource, GeoPackStatusView, GeoPackStore, MAX_GEO_PACK_BYTES,
    MAX_GEO_PACK_ENTRIES, MAX_GEO_TAGS, load_geo_pack_with_recovery, save_geo_pack_atomic,
};
pub use hot_reload::{
    AtomicRuleSet, ConnectionRouteChange, RouteHotReloadDiff, RuleSet, diff_affected_connections,
    should_close_on_route_change,
};
pub use multi_exit_planner::{
    ActiveExitGroupSummary, ActiveExitSummary, BorrowedCircleSummary, CircleIsolationContext,
    CrossCircleDecision, MAX_MULTI_EXIT_BINDINGS, MultiExitBinding, MultiExitDecision,
    MultiExitPlanner, MultiExitQuery, SourceSelector, TargetRef,
};
pub use node_policy::{
    MAX_NODE_POLICIES, MAX_NODE_POLICY_CONDITIONS, MAX_USER_RULES, MatchedLayer, NodePolicy,
    NodePolicyMode, NodePolicyView, UntrustedNodePolicyDto, validate_node_policy_name,
};
pub use outbound_group::{
    EPHEMERAL_POOL_DISPLAY_NAME, EPHEMERAL_POOL_GROUP_ID, GroupSelectionOutcome,
    MAX_GROUP_BINDING_LEN, MAX_GROUP_BINDINGS, MAX_GROUP_NAME_LEN, MAX_GROUP_NODES,
    MAX_NODE_ID_LEN, MAX_OUTBOUND_GROUPS, OutagePolicy, OutboundGroup, OutboundGroupError,
    OutboundGroupKind, OutboundGroupSpec, OutboundGroupStore, OutboundGroupStrategy,
};
pub use process::{
    InMemoryProcessResolver, MacOsProcessResolver, NoopProcessResolver, ProcessAncestor,
    ProcessIdentity, ProcessResolver,
};
pub use protocol_ladder::{
    DEFAULT_DEMOTE_THRESHOLD, DEFAULT_LADDER_BASE_COOLDOWN, DEFAULT_LADDER_MAX_COOLDOWN,
    DEFAULT_LADDER_MIN_DWELL, DEFAULT_LADDER_SCOPE, DEFAULT_QUIC_BLOCK_WEIGHT,
    DEFAULT_RECOVERY_PROBES, LadderConfig, LadderFailureSignal, LadderSelectionOutcome,
    LadderTierState, LadderTransition, MAX_LADDER_SCOPES, ProtocolLadder, ProtocolLadderStatusView,
    ProtocolTier, ProtocolTierStatusView, classify_node_tier,
};
pub use proxy_group::{
    LoadBalanceMode, ProxyGroupDecision, ProxyGroupRouter, ProxyGroupSpec, ProxyGroupStrategy,
};
pub use region::{
    PolicyTarget, RegionGroupSummary, RegionSelectOutcome, build_outbound_group_candidates,
    detect_node_region, detect_region_from_name, is_auto_policy_target, list_region_groups,
    normalize_region_code, resolve_policy_target,
};
pub use rule_draft::{
    MAX_RULE_DRAFT_PROMPT_BYTES, RuleDraftInput, RuleDraftPreview, build_rule_draft_preview,
};
pub use rules_store::{
    RuleCondition, RulesDocument, UntrustedConditionDto, UserRouteRule, UserRuleCondition,
    UserRuleConditionView, UserRuleView, load_rules_document_with_recovery, load_user_rules,
    load_user_rules_with_recovery, sanitize_and_filter_node_policies,
    sanitize_and_filter_user_rules, sanitize_user_rules, save_rules_document_atomic,
    save_user_rules_atomic, validate_rule_outbound_target,
};
pub use rulesets::{
    DEFAULT_GEOSITE_URL, MAX_REMOTE_RULESETS, RemoteRuleSetEntry, RuleSetsStore, RulesetAutoUpdate,
    RulesetBehavior, RulesetFormat, count_ruleset_entries, load_rulesets_with_recovery,
    save_rulesets_atomic,
};
pub use service_packs::{
    ServicePackDef, ServicePackSummary, all_service_packs, list_service_pack_summaries,
    lookup_service_pack,
};
pub use wifi_guard::{
    MAX_SSID_LEN, MAX_TRUSTED_SSIDS, UntrustedWifiAction, WifiGuardDecisionKind,
    WifiGuardEphemeral, WifiGuardEvaluation, WifiGuardPolicy, WifiGuardPolicyView,
    WifiGuardTransition, WifiTrustState, load_wifi_guard_with_recovery, save_wifi_guard_atomic,
    validate_ssid, validate_trusted_ssids,
};

/// Declarative routing matcher supporting domains, service packs, app/process trees,
/// API endpoints, process+target pairs, CIDRs, and boolean combinators.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum RuleExpr {
    DomainExact(String),
    DomainSuffix(String),
    DomainKeyword(String),
    IpCidr(String),
    GeoIp(String),
    GeoSite(String),
    DstPort(u16),
    MatchAll,
    ServicePack(String),
    AppProcess {
        name_or_bundle: String,
        include_children: bool,
    },
    ApiEndpoint {
        host: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
        #[serde(skip_serializing_if = "Option::is_none")]
        path_prefix: Option<String>,
    },
    ProcessAndTarget {
        process: String,
        target_host: String,
    },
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
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub app_ancestors: Vec<String>,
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

    pub fn with_app(mut self, app_name: Option<String>, app_ancestors: Vec<String>) -> Self {
        self.app_name = app_name;
        self.app_ancestors = app_ancestors;
        self
    }

    pub fn with_endpoint(mut self, port: Option<u16>, path: Option<String>) -> Self {
        self.port = port;
        self.path = path;
        self
    }
}

/// Decision produced by the 4-layer routing engine (RSI #06 Serialize-only wire view).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RouteDecision {
    pub outbound: String,
    pub matched_rule: String,
    pub matched_layer: MatchedLayer,
}

impl RouteDecision {
    /// Canonical matched rule identifier (alias for `matched_rule`).
    pub fn matched_rule_id(&self) -> &str {
        &self.matched_rule
    }
}

/// Active connection descriptor used for selective invalidation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveConnection {
    pub conn_id: String,
    pub query: RouteQuery,
    pub current_outbound: String,
}

impl RuleExpr {
    /// Parse a `RuleExpr` directly from a parsed `serde_json::Value` without monomorphizing
    /// `serde_json::Deserializer<StrRead>` for `RuleExpr` / `StrictVal`.
    #[inline(never)]
    pub fn from_json_value(v: &serde_json::Value) -> Option<Self> {
        parse_rule_expr_val(v, 0)
    }
}

fn parse_rule_expr_val(v: &serde_json::Value, depth: usize) -> Option<RuleExpr> {
    if depth > 64 {
        return None;
    }
    let obj = v.as_object()?;
    let tag = obj.get("type")?.as_str()?;
    if tag == "match_all" {
        return Some(RuleExpr::MatchAll);
    }
    let val = obj.get("value")?;
    let s = || val.as_str().map(str::to_owned);
    match tag {
        "domain_exact" => Some(RuleExpr::DomainExact(s()?)),
        "domain_suffix" => Some(RuleExpr::DomainSuffix(s()?)),
        "domain_keyword" => Some(RuleExpr::DomainKeyword(s()?)),
        "ip_cidr" => Some(RuleExpr::IpCidr(s()?)),
        "geo_ip" => Some(RuleExpr::GeoIp(s()?)),
        "geo_site" => Some(RuleExpr::GeoSite(s()?)),
        "service_pack" => Some(RuleExpr::ServicePack(s()?)),
        "dst_port" => Some(RuleExpr::DstPort(u16::try_from(val.as_u64()?).ok()?)),
        "app_process" => {
            let m = val.as_object()?;
            let name_or_bundle = m.get("name_or_bundle")?.as_str()?.to_owned();
            let include_children = match m.get("include_children") {
                None => true,
                Some(b) => b.as_bool()?,
            };
            Some(RuleExpr::AppProcess {
                name_or_bundle,
                include_children,
            })
        }
        "api_endpoint" => {
            let m = val.as_object()?;
            let host = m.get("host")?.as_str()?.to_owned();
            let port = match m.get("port") {
                None | Some(serde_json::Value::Null) => None,
                Some(p) => Some(u16::try_from(p.as_u64()?).ok()?),
            };
            let path_prefix = match m.get("path_prefix") {
                None | Some(serde_json::Value::Null) => None,
                Some(p) => Some(p.as_str()?.to_owned()),
            };
            Some(RuleExpr::ApiEndpoint {
                host,
                port,
                path_prefix,
            })
        }
        "process_and_target" => {
            let m = val.as_object()?;
            Some(RuleExpr::ProcessAndTarget {
                process: m.get("process")?.as_str()?.to_owned(),
                target_host: m.get("target_host")?.as_str()?.to_owned(),
            })
        }
        "and" | "or" => {
            let arr = val.as_array()?;
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(parse_rule_expr_val(item, depth + 1)?);
            }
            if tag == "and" {
                Some(RuleExpr::And(out))
            } else {
                Some(RuleExpr::Or(out))
            }
        }
        "not" => Some(RuleExpr::Not(Box::new(parse_rule_expr_val(
            val,
            depth + 1,
        )?))),
        _ => None,
    }
}
