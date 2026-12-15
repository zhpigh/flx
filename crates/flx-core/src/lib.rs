//! Pure, GUI-free single-core engine for `flx` (Apache-2.0).

pub mod config;
pub mod diagnose;
pub mod dns;
pub mod future;
pub mod host;
pub mod isolated_proxy;
pub mod outbound;
pub mod plane;
pub mod routing;
pub mod safety;
pub mod script;

pub use config::legacy::{
    ImportReport, LegacyWeakCryptoWarning, detect_legacy_warnings, format_legacy_warning_diagnostic,
};
pub use config::subscription::{
    DEFAULT_AUTO_REFRESH_SECS, MAX_AUTO_REFRESH_SECS, MAX_SUBSCRIPTION_GROUP_LEN,
    MAX_SUBSCRIPTION_GROUPS, MAX_SUBSCRIPTION_URL_LEN, MAX_USERINFO_HEADER_LEN, SubscriptionMeta,
    SubscriptionMetaView, SubscriptionUserinfo, load_subscriptions_with_recovery,
    save_subscriptions_atomic, upsert_subscription_meta,
};
pub use config::surge::{SurgeProxyGroup, SurgeRule, parse_surge_conf};
pub use config::wg_quick::{WgQuickConfig, WgQuickInterface, WgQuickPeer, parse_wg_quick_conf};
pub use config::{
    CaptureMode, ConfigError, EffectiveTheme, LoadRecoveryMeta, OutboundNode, OutboundNodeView,
    OutboundProtocol, Profile, RoutingMode, ThemeMode, ThemePreference, backup_path_for,
    filter_routable_proxy_nodes, is_hard_info_placeholder_node, is_info_placeholder_name,
    is_info_placeholder_node, is_placeholder_server, is_reserved_outbound_name,
    is_sensitive_transport_option_key, load_profile_with_recovery, sanitize_control_text,
    sanitize_outbound_node, sanitize_profile, select_safe_fallback_outbound,
    strip_reserved_transport_options, write_atomic_restricted_file,
};
pub use diagnose::{DiagnoseOutcome, DiagnoseReport, DiagnoseStep, diagnose_url};
pub use dns::{
    DEFAULT_DNS_CACHE_CAPACITY, DEFAULT_DNS_TTL_SECS, DEFAULT_FAKE_IP_BASE,
    DEFAULT_FAKE_IP_CAPACITY, DEFAULT_FAKE_IP_PREFIX, DnsEngineStats, DnsResolutionSource,
    DnsResolveOutcome, DnsUpstreamRoute, FakeIpPool, MESH_DNS_SUFFIX, UnifiedDnsConfig,
    UnifiedDnsEngine, sniffer,
};
pub use future::{
    DefaultKeyExchangeNegotiator, IntentChannelStrategy, IntentRoute, IntentRoutePlan,
    KeyExchangeNegotiator, KeyExchangeOffer, KeyExchangeSuite, MediumCapabilities, MediumTransport,
    TransportMedium, contains_forbidden_host_char, extract_canonical_host, plan_intent_route,
};
pub use isolated_proxy::{IsolatedProxyInfo, IsolatedProxyManager};
pub use outbound::{
    CarrierKind, CryptoSuiteId, DialContext, DialerRegistry, Outbound, OutboundDialer,
    OutboundError, TargetAddr, Transport, TransportPolymorph, build_outbound,
};
pub use plane::{ClientPlane, MAX_UNTRUSTED_TTL_SECS, PlaneContext, QosClass, TrustLevel};
pub use routing::{
    ActiveConnection, AdaptiveNodeScorer, AdaptiveScorerConfig, CircuitState, CircuitStateKind,
    InMemoryProcessResolver, MAX_ADAPTIVE_TRACKED_NODES, MAX_AUTO_FAILOVER_HOPS,
    MacOsProcessResolver, NodeHealthSnapshot, NoopProcessResolver, PolicyTarget, ProcessAncestor,
    ProcessIdentity, ProcessResolver, RegionGroupSummary, RegionSelectOutcome, RouteDecision,
    RouteQuery, RouteRule, RoutingEngine, RuleExpr, ServicePackDef, ServicePackSummary,
    UntrustedConditionDto, UntrustedWifiAction, UserRouteRule, UserRuleCondition, UserRuleView,
    WifiGuardDecisionKind, WifiGuardEphemeral, WifiGuardEvaluation, WifiGuardPolicy,
    WifiGuardPolicyView, WifiGuardTransition, WifiTrustState, all_service_packs,
    build_outbound_group_candidates, build_region_member_groups, compute_invalidated_connections,
    detect_node_region, detect_region_from_name, is_auto_policy_target, list_region_groups,
    list_region_groups_adaptive, list_service_pack_summaries, load_user_rules,
    load_user_rules_with_recovery, load_wifi_guard_with_recovery, lookup_service_pack,
    normalize_region_code, resolve_policy_target, resolve_policy_target_adaptive,
    sanitize_user_rules, save_user_rules_atomic, save_wifi_guard_atomic,
    validate_rule_outbound_target, validate_ssid, validate_trusted_ssids,
};
pub use safety::engine::{ChangeOutcome, ControlPlane, RoutingSnapshot};
pub use safety::sub_ops::GroupNodesRemovalOutcome;
pub use safety::{
    Actor, AntiSelfLockoutPins, AuditEntry, GuardrailError, PendingTransaction, Snapshot,
    StatusView, TempRuleLease,
};
pub use script::{
    CompiledScript, SandboxEngine, ScriptBudget, ScriptContext, ScriptDecision, ScriptError,
};
