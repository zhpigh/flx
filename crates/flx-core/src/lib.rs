//! Pure, GUI-free single-core engine for `flx` (Apache-2.0).

pub mod brain;
pub mod capture;
pub mod compact;
pub mod config;
pub mod diagnose;
pub mod dns;
pub mod feedback;
pub mod future;
pub mod host;
pub mod iceberg;
pub mod isolated_proxy;
pub mod json_compact;
pub mod outbound;
pub mod permissions;
pub mod plane;
pub mod routing;
pub mod safety;
pub mod script;
pub mod strict_json;
pub mod sub_share;
pub mod subscription;
pub mod tun_guard;
pub mod vec_map;

pub use brain::{
    BRAIN_KEY_SLOT_DOMAIN_PREFIX, BRAIN_LEASE_FINGERPRINT_CTX, BRAIN_LEASE_VERIFIER_CTX,
    BRAIN_OWNER_TAG_CTX, BRAIN_SCHEMA_V1, BRAIN_SYNC_MAC_PREFIX, BrainCrdtEntry, BrainDeviceKind,
    BrainDeviceRecord, BrainError, BrainHlc, BrainKeySlotEnvelope, BrainLeaseAuditEntry,
    BrainLeaseIssueOutcome, BrainLeaseKind, BrainLeaseManager, BrainLeaseRecord, BrainLeaseSpec,
    BrainLeaseToken, BrainLeaseVerifyOutcome, BrainLeaseVerifyRequest, BrainLeaseView,
    BrainModelRouter, BrainProviderRegion, BrainRouteDecision, BrainRouteMode, BrainRouteQuery,
    BrainRouteTarget, BrainSyncPayload, BrainSyncStatusView, BrainSyncStore,
    DEFAULT_BRAIN_MAX_CLOCK_DRIFT_MS, DEFAULT_BRAIN_RATE_LIMIT_PER_MIN, DeviceRevokeReceipt,
    MAX_BRAIN_ALLOWED_MODELS, MAX_BRAIN_ALLOWED_TARGETS, MAX_BRAIN_AUDIT_ENTRIES,
    MAX_BRAIN_DEVICES, MAX_BRAIN_LEASE_CALLS, MAX_BRAIN_LEASE_TTL_SECS, MAX_BRAIN_LEASES,
    MAX_BRAIN_RATE_LIMIT_PER_MIN, MAX_BRAIN_SYNC_ENTRIES, MAX_BRAIN_TARGET_LEN, UpstreamSecretSlot,
    WearableRelayPlan, validate_allowed_targets, validate_bot_target,
};
pub use capture::{
    BypassReason, CAPTURE_REDACTED, CaptureEngine, CapturePolicySnapshot, CaptureRecordInput,
    DEFAULT_WATERFALL_CAPACITY, DEFAULT_WATERFALL_LIST_LIMIT, HeaderPair,
    MAX_CUSTOM_BYPASS_DOMAINS, MAX_HEADER_NAME_LEN, MAX_HEADER_VALUE_LEN, MAX_HEADERS_PER_MESSAGE,
    MAX_MOCK_BODY_BYTES, MAX_REPLAY_BODY_BYTES, MAX_REWRITE_RULES, MAX_WATERFALL_CAPACITY,
    MAX_WATERFALL_LIST_LIMIT, MockResponseSpec, ReplaySource, RewriteOutcome, RewriteRule,
    WaterfallEntry, WaterfallPage, WaterfallQuery, WaterfallTimings, apply_header_mutations,
    check_sensitive_bypass, evaluate_request_rewrites, export_har_1_2, format_unix_ms_iso8601,
    is_sensitive_header_name, is_sensitive_query_key, looks_like_secret_value, measured_stage_ms,
    redact_header_value, redact_headers, redact_url, validate_header_name, validate_header_pair,
    validate_rewrite_rules,
};
pub use compact::{
    compact_sort, compact_sort_by, compact_sort_by_key, spawn_blocking_boxed, spawn_boxed,
    to_compact_json_string, to_compact_json_vec,
};
pub use config::backup::{
    BackupBundle, BackupCircleRecord, BackupError, BackupMeshMetadata, BackupSubscriptionRecord,
    DEFAULT_BACKUP_KDF_ITERATIONS, FLX_BACKUP_HEADER_LEN, FLX_BACKUP_MAGIC,
    FLX_BACKUP_SCHEMA_VERSION, export_flx_backup_file, import_flx_backup_file, open_flx_backup,
    seal_flx_backup, seal_flx_backup_with_iterations,
};
pub use config::legacy::{
    ImportReport, LegacyWeakCryptoWarning, detect_legacy_warnings, format_legacy_warning_diagnostic,
};
pub use config::open_access::{
    DEFAULT_OPEN_ACCESS_HTTP_PORT, DEFAULT_OPEN_ACCESS_TIMEOUT_SEC, OpenAccessConfig,
    load_open_access_with_recovery, normalize_open_access_policy, save_open_access_atomic,
};
pub use config::sub_opts::{
    MAX_SUB_SYNC_ERROR_LEN, MAX_SUB_USER_AGENT_LEN, SubFetchVia, normalize_sub_user_agent,
    resolve_sub_user_agent_header, sanitize_sync_error,
};
pub use config::subscription::{
    DEFAULT_AUTO_REFRESH_SECS, MAX_AUTO_REFRESH_SECS, MAX_SUBSCRIPTION_GROUP_LEN,
    MAX_SUBSCRIPTION_GROUPS, MAX_SUBSCRIPTION_URL_LEN, MAX_USERINFO_HEADER_LEN, SubscriptionMeta,
    SubscriptionMetaView, SubscriptionUserinfo, load_subscriptions_with_recovery,
    save_subscriptions_atomic, upsert_subscription_meta,
};
pub use config::surge::{SurgeProxyGroup, SurgeRule, parse_surge_conf};
pub use config::wg_quick::{
    WgAmneziaOpts, WgQuickConfig, WgQuickInterface, WgQuickPeer, parse_wg_quick_conf,
};
pub use config::{
    CaptureMode, ConfigError, EffectiveTheme, LoadRecoveryMeta, OutboundNode, OutboundNodeView,
    OutboundProtocol, Profile, RoutingMode, ThemeMode, ThemePreference, backup_path_for,
    filter_routable_proxy_nodes, filter_routable_proxy_nodes_with_registry,
    is_hard_info_placeholder_node, is_info_placeholder_name, is_info_placeholder_node,
    is_placeholder_server, is_reserved_outbound_name, is_sensitive_transport_option_key,
    load_profile_with_recovery, sanitize_control_text, sanitize_outbound_node, sanitize_profile,
    select_default_outbound, select_default_outbound_with_registry, select_safe_fallback_outbound,
    strip_reserved_transport_options, write_atomic_restricted_file,
};
pub use diagnose::{
    DEFAULT_PROBE_CONCURRENCY, DEFAULT_PROBE_TIMEOUT_MS, DiagnoseOutcome, DiagnoseReport,
    DiagnoseStep, MAX_PROBE_CONCURRENCY, MAX_PROBE_TIMEOUT_MS, MIN_PROBE_TIMEOUT_MS,
    NodeProbeResult, ProbeLatency, ResolvedProbeTarget, TcpLatencyProber, TcpLatencyProberConfig,
    apply_probe_results_to_scorer, classify_resolved_node_addrs, diagnose_url,
    diagnose_url_with_registry, is_fake_ip, is_public_external_hostname,
    probe_preflight_skip_reason,
};
pub use dns::{
    DEFAULT_DNS_CACHE_CAPACITY, DEFAULT_DNS_FAILURE_THRESHOLD, DEFAULT_DNS_FALLBACK_COOLDOWN,
    DEFAULT_DNS_RECOVERY_PROBES, DEFAULT_DNS_TTL_SECS, DEFAULT_FAKE_IP_BASE,
    DEFAULT_FAKE_IP_CAPACITY, DEFAULT_FAKE_IP_PREFIX, DnsAnomalyKind, DnsEngineStats,
    DnsHealthSnapshot, DnsHealthState, DnsHealthWatchdog, DnsResolutionSource, DnsResolveOutcome,
    DnsUpstreamRoute, DnsWatchdogConfig, FakeIpPool, MESH_DNS_SUFFIX, UnifiedDnsConfig,
    UnifiedDnsEngine, is_magic_flx_domain, normalize_dns_host, sniffer,
};
pub use feedback::{
    AnonymousRelayOption, CrashNotice, CrashNoticeDraft, CrashNoticeStore,
    DEFAULT_ANONYMOUS_RELAY_URL, DEFAULT_FEEDBACK_EMAIL, DEFAULT_FRICTION_RING_CAPACITY,
    DEFAULT_GITHUB_REPO, FEEDBACK_SCHEMA_VERSION, FeedbackDiagnostics, FeedbackDraft,
    FeedbackEndpoints, FeedbackEnv, FeedbackError, FeedbackKind, FeedbackPayload, FeedbackPreview,
    FeedbackProduct, FeedbackSanitizer, FeedbackSource, FrictionCategory, FrictionCluster,
    FrictionEvent, FrictionEventDraft, FrictionRing, GithubSubmissionOption, LocalBundleFiles,
    MAX_ANONYMOUS_PAYLOAD_BYTES, MAX_CRASH_NOTICE_BYTES, MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN,
    MailtoSubmissionOption, RedactionReport, SubmissionChannels, build_feedback_preview,
    validate_submit_gate, write_local_bundle,
};
pub use future::{
    DefaultKeyExchangeNegotiator, IntentChannelStrategy, IntentRoute, IntentRoutePlan,
    KeyExchangeNegotiator, KeyExchangeOffer, KeyExchangeSuite, MediumCapabilities, MediumTransport,
    TransportMedium, contains_forbidden_host_char, extract_canonical_host, plan_intent_route,
};
pub use isolated_proxy::hook::{ProxyConnGuard, ProxyConnHook, ProxyConnMeta, wait_cancel_rx};
pub use isolated_proxy::{IsolatedProxyInfo, IsolatedProxyManager};
pub use json_compact::{
    JsonObj, from_json_value, json_empty_obj, json_obj, jval, to_json_value, to_pretty_json_string,
    to_pretty_json_vec,
};
pub use outbound::{
    CarrierKind, CryptoSuiteId, DialContext, DialerRegistry, Outbound, OutboundDialer,
    OutboundError, TargetAddr, Transport, TransportPolymorph, build_outbound,
};
pub use permissions::{
    DegradeReason, HotMountCapability, HotMountDiff, HotMountTracker, LocalizedPermissionCopy,
    PERMISSIONS_PROTOCOL, PermissionError, PermissionKind, PermissionMetadata, PermissionSnapshot,
    PermissionSpecView, PermissionState, PrePromptDecision, PrePromptPolicy, PrePromptRequest,
    SilentPreflightSpec, TccGuardRule, TccGuardViolation, flx_permission_specs,
    is_allowlisted_deep_link, resolve_permission_deeplink, scan_source_for_tcc_violations,
    silent_preflight_specs, tcc_guard_checklist,
};
pub use plane::{ClientPlane, MAX_UNTRUSTED_TTL_SECS, PlaneContext, QosClass, TrustLevel};
pub use routing::{
    ActiveConnection, ActiveExitGroupSummary, ActiveExitSummary, AdaptiveNodeScorer,
    AdaptiveScorerConfig, AtomicRuleSet, AutoEvolveCandidate, AutoEvolveConfig,
    AutoEvolveObservation, AutoEvolveObserveOutcome, AutoEvolvePreferenceView,
    AutoEvolveRouteDecision, AutoEvolveRoutingEngine, AutoEvolveStatusView, AutoQuarantineConfig,
    BorrowedCircleSummary, CircleIsolationContext, CircuitState, CircuitStateKind,
    ConflictDiagnosticsSummary, ConflictSeverity, ConnectionRouteChange, CrossCircleDecision,
    DEFAULT_EVOLVE_BASE_COOLDOWN_MS, DEFAULT_EVOLVE_HYSTERESIS_MARGIN,
    DEFAULT_EVOLVE_LOSS_FAILOVER_BPS, DEFAULT_EVOLVE_MAX_COOLDOWN_MS, DEFAULT_EVOLVE_RST_THRESHOLD,
    DEFAULT_EVOLVE_SWITCH_COOLDOWN_MS, DEFAULT_FAILOVER_COOLDOWN_MS,
    DEFAULT_FAILOVER_FAILURE_THRESHOLD, DEFAULT_FAILOVER_GROUP, DEFAULT_GEOSITE_URL,
    DEFAULT_LADDER_SCOPE, DEFAULT_QUARANTINE_BASE_COOLDOWN, DEFAULT_QUARANTINE_FAILURE_THRESHOLD,
    DEFAULT_QUARANTINE_MAX_COOLDOWN, DEFAULT_QUARANTINE_MAX_JITTER_MS, EPHEMERAL_POOL_DISPLAY_NAME,
    EPHEMERAL_POOL_GROUP_ID, EwmaAutoFailoverEngine, FailoverConfig, FailoverEvalInput,
    FailoverEvalOutcome, FailoverNodeMetric, FailoverStatusView, FailoverSwitchRecord,
    GeoPackSnapshot, GeoPackSource, GeoPackStatusView, GeoPackStore, GroupFailoverStatusView,
    GroupSelectionOutcome, InMemoryProcessResolver, LadderConfig, LadderFailureSignal,
    LadderSelectionOutcome, LadderTierState, LadderTransition, MAX_ADAPTIVE_TRACKED_NODES,
    MAX_AUTO_EVOLVE_EXITS_PER_TARGET, MAX_AUTO_EVOLVE_LOSS_BPS, MAX_AUTO_EVOLVE_RST_COUNT,
    MAX_AUTO_EVOLVE_TARGETS, MAX_AUTO_EVOLVE_TTFB_MS, MAX_AUTO_FAILOVER_HOPS,
    MAX_FAILOVER_COOLDOWN_MS, MAX_FAILOVER_FAILURE_THRESHOLD, MAX_FAILOVER_GROUPS,
    MAX_GEO_PACK_BYTES, MAX_GEO_PACK_ENTRIES, MAX_GEO_TAGS, MAX_GROUP_NAME_LEN, MAX_GROUP_NODES,
    MAX_MULTI_EXIT_BINDINGS, MAX_NODE_ID_LEN, MAX_NODE_POLICIES, MAX_NODE_POLICY_CONDITIONS,
    MAX_OUTBOUND_GROUPS, MAX_PATH_PREFIX_LEN, MAX_PROCESS_NAME_LEN, MAX_REMOTE_RULESETS,
    MAX_RULE_DRAFT_PROMPT_BYTES, MAX_USER_RULES, MIN_FAILOVER_COOLDOWN_MS,
    MIN_FAILOVER_FAILURE_THRESHOLD, MacOsProcessResolver, MatchedLayer, MultiExitBinding,
    MultiExitDecision, MultiExitPlanner, MultiExitQuery, MultiSubscriptionHealthSummary,
    NodeHealthSnapshot, NodePolicy, NodePolicyMode, NodePolicyView, NoopProcessResolver,
    OutagePolicy, OutboundGroup, OutboundGroupError, OutboundGroupKind, OutboundGroupSpec,
    OutboundGroupStore, OutboundGroupStrategy, ParsedTargetEndpoint, PolicyTarget, ProcessAncestor,
    ProcessIdentity, ProcessResolver, ProtocolLadder, ProtocolLadderStatusView, ProtocolTier,
    ProtocolTierStatusView, QuarantineReason, RegionGroupSummary, RegionSelectOutcome,
    RemoteRuleSetEntry, RouteDecision, RouteHotReloadDiff, RouteQuery, RouteRule, RoutingEngine,
    RuleAndSubDiagnostics, RuleAndSubDiagnosticsReport, RuleCondition, RuleConflictItem,
    RuleConflictKind, RuleDraftInput, RuleDraftPreview, RuleExpr, RuleSet, RuleSetsStore,
    RulesDocument, RulesetAutoUpdate, RulesetBehavior, RulesetFormat, ServicePackDef,
    ServicePackSummary, SourceSelector, SubscriptionConflictItem, SubscriptionConflictKind,
    SubscriptionGroupHealth, TargetRef, UntrustedConditionDto, UntrustedNodePolicyDto,
    UntrustedWifiAction, UserRouteRule, UserRuleCondition, UserRuleConditionView, UserRuleView,
    WifiGuardDecisionKind, WifiGuardEphemeral, WifiGuardEvaluation, WifiGuardPolicy,
    WifiGuardPolicyView, WifiGuardTransition, WifiTrustState, all_service_packs,
    build_outbound_group_candidates, build_region_member_groups, build_rule_draft_preview,
    classify_node_tier, compute_auto_evolve_score, compute_invalidated_connections,
    count_ruleset_entries, detect_node_region, detect_region_from_name, diff_affected_connections,
    format_api_endpoint_summary, host_matches_exact, is_auto_policy_target, list_region_groups,
    list_region_groups_adaptive, list_service_pack_summaries, load_auto_evolve_with_recovery,
    load_geo_pack_with_recovery, load_rules_document_with_recovery, load_rulesets_with_recovery,
    load_user_rules, load_user_rules_with_recovery, load_wifi_guard_with_recovery,
    lookup_service_pack, normalize_evolve_target, normalize_region_code, parse_protocol_tier,
    parse_target_endpoint, path_prefix_matches, resolve_policy_target,
    resolve_policy_target_adaptive, resolve_policy_target_adaptive_with_incumbent,
    sanitize_and_filter_node_policies, sanitize_and_filter_user_rules, sanitize_user_rules,
    save_auto_evolve_atomic, save_geo_pack_atomic, save_rules_document_atomic,
    save_rulesets_atomic, save_user_rules_atomic, save_wifi_guard_atomic,
    select_best_outbound_adaptive, should_close_on_route_change, summarize_subscription_health_at,
    summarize_subscription_health_with_registry_at, validate_api_endpoint,
    validate_node_policy_name, validate_path_prefix, validate_process_name,
    validate_rule_outbound_target, validate_ssid, validate_target_host, validate_trusted_ssids,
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
pub use sovereign_proto::{
    AntiDriftValidator, MessageOrigin, ObservedEnvelope, PlaneId, PrivacyMaskDecision,
    REDACTED_MARKER, Redactor, SensitiveContext,
};
pub use strict_json::{
    MAX_IDENTIFIER_SLUG_LEN, MAX_STRICT_JSON_DEPTH, is_valid_identifier_slug, is_valid_peer_id,
    parse_strict_json_bytes, parse_strict_json_str, validate_strict_json_bytes,
    validate_strict_json_str,
};
pub use sub_share::{
    MAX_SUB_SHARE_GRANTS, MAX_SUB_SHARE_REQUESTS, SharedNodeDeliverable, SubShareDeliveryView,
    SubShareGrantView, SubShareMode, SubShareRequestState, SubShareRequestView,
    SubShareRevokeOutcome, SubShareStore, SubSummaryView, load_sub_share_store_with_recovery,
    save_sub_share_store_atomic, seal_full_sync_bundle, unseal_full_sync_bundle,
};
pub use subscription::{
    ImportWarning, ImportWarningCode, MAX_IMPORT_WARNINGS, MAX_INFO_BANNERS,
    MAX_SUBSCRIPTION_NODES, MAX_SUBSCRIPTION_PAYLOAD_BYTES, MAX_SUBSCRIPTION_RULES, PortRange,
    SubscriptionDeepLinkKind, SubscriptionFormat, SubscriptionImportOptions,
    SubscriptionImportResult, SubscriptionInfoMetadata, UnpackedSubscriptionUrl,
    detect_subscription_format, import_subscription_auto, import_subscription_with_options,
    normalize_alpn_str, normalize_protocol_node, parse_bounded_timeout_ms, parse_port_ranges,
    unwrap_subscription_deeplink, unwrap_subscription_deeplink_syntax,
    unwrap_subscription_deeplink_with_loopback,
};
pub use tun_guard::{
    DEFAULT_UTUN_BYPASS_FWMARK, UTUN_SELFHEAL_SLA_MS, UtunAntiLoopPolicy, UtunFlowMeta,
    UtunLeaseSnapshot, UtunLoopBypassReason, UtunLoopDecision, UtunProtocol,
    extract_dns_upstream_ips, parse_upstream_spec_ip,
};
pub use vec_map::{VecMap, VecSet};

/// Parse UTF-8 JSON bytes strictly (RSI #21: recursively rejects duplicate object keys
/// directly on the raw byte stream before typed or dynamic deserialization).
pub fn parse_json_utf8<T: serde::de::DeserializeOwned>(raw: &[u8]) -> Result<T, serde_json::Error> {
    strict_json::parse_strict_json_bytes(raw)
}
