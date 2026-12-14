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
pub use config::surge::{SurgeProxyGroup, SurgeRule, parse_surge_conf};
pub use config::wg_quick::{WgQuickConfig, WgQuickInterface, WgQuickPeer, parse_wg_quick_conf};
pub use config::{
    CaptureMode, ConfigError, EffectiveTheme, OutboundNode, OutboundNodeView, OutboundProtocol,
    Profile, RoutingMode, ThemeMode, ThemePreference, is_reserved_outbound_name,
    is_sensitive_transport_option_key, strip_reserved_transport_options,
    write_atomic_restricted_file,
};
pub use diagnose::{DiagnoseOutcome, DiagnoseReport, DiagnoseStep, diagnose_url};
pub use dns::{FakeIpPool, sniffer};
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
    ActiveConnection, InMemoryProcessResolver, MacOsProcessResolver, NoopProcessResolver,
    PolicyTarget, ProcessAncestor, ProcessIdentity, ProcessResolver, RegionGroupSummary,
    RegionSelectOutcome, RouteDecision, RouteQuery, RouteRule, RoutingEngine, RuleExpr,
    ServicePackDef, ServicePackSummary, UntrustedConditionDto, UserRouteRule, UserRuleCondition,
    UserRuleView, all_service_packs, build_outbound_group_candidates,
    compute_invalidated_connections, detect_node_region, detect_region_from_name,
    is_auto_policy_target, list_region_groups, list_service_pack_summaries, load_user_rules,
    lookup_service_pack, normalize_region_code, resolve_policy_target, save_user_rules_atomic,
    validate_rule_outbound_target,
};
pub use safety::engine::{ChangeOutcome, ControlPlane, RoutingSnapshot};
pub use safety::{
    Actor, AntiSelfLockoutPins, AuditEntry, GuardrailError, PendingTransaction, Snapshot,
    StatusView, TempRuleLease,
};
pub use script::{
    CompiledScript, SandboxEngine, ScriptBudget, ScriptContext, ScriptDecision, ScriptError,
};
