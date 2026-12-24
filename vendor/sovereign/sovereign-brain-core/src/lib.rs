//! `sovereign-brain-core`: shared zero-UI AI brain configuration, authenticated encrypted
//! `vault.enc`, local CLI & model engine scanner, cloud presets/benchmark, and failover/budget/privacy
//! router (`sovereign.brain.v1`) shared across all 6 sovereign apps (`jvs`, `ori`, `emo`, `flx`, `mgo`, `sen`).

pub mod cloud;
pub mod error;
pub mod failover;
pub mod prefs;
pub mod scanner;
pub mod store;
pub mod sync_lease;
pub mod types;

pub use cloud::{
    add_account_profile, apply_benchmarks_to_endpoint, apply_cloud_endpoint_update,
    build_cloud_endpoint, check_base_url_key_transition, cloud_presets, curated_cloud_models,
    delete_endpoint_with_vault, detect_deprecated_and_suggest, edit_endpoint,
    endpoint_has_bound_vault_key, find_cloud_preset, infer_model_capabilities,
    infer_supports_reasoning, is_loopback_url, normalize_cloud_base_url_for_compare,
    parse_anthropic_models_json, parse_gemini_models_json, parse_openai_models_json,
    protocol_for_provider, remove_account_profile, sanitize_upstream_error, sort_models_by_fastest,
    validate_cloud_base_url, validate_model_name, validate_safe_cloud_url, CloudClient,
    CloudEndpointUpdate, CloudEndpointUpdateReceipt, CloudPreset, CloudProtocol,
    EndpointEditReceipt, FetchModelsResult, ModelBenchResult, MAX_SELECTIVE_BENCH_MODELS,
};
pub use error::BrainError;
pub use failover::{
    parse_retry_after_secs, record_rate_limit, refresh_expired_cooldowns, BrainResolution,
    BrainRouter, BudgetCheckResult, BudgetLedger, BudgetUsageData, FailoverAction, LeaseUsage,
    ResolveRequest, DEFAULT_COOLDOWN_SECS, MAX_USAGE_FILE_BYTES,
};
pub use prefs::{
    capability_human_label, detect_system_locale, format_speed_metrics, i18n_bundle_for_locale,
    load_app_prefs, load_prefs, normalize_core_locale, prefs_mtime_ms, save_app_prefs_atomic,
    save_prefs_atomic, translate, validate_app_id, verify_i18n_completeness, PrefsStore,
    SovereignLanguage, SovereignPrefs, SovereignTheme, CORE_I18N_LOCALES,
    FORBIDDEN_BRAIN_UI_JARGON, MAX_APP_CONFIG_FILE_BYTES, MAX_PREFS_FILE_BYTES,
    SOVEREIGN_APP_CONFIG_SCHEMA, SOVEREIGN_PREFS_SCHEMA, VALID_SOVEREIGN_APPS,
};
pub use scanner::{
    default_config_dir_env, default_harness_models, discover_harness_models, harness_specs,
    is_safe_executable, scan_local_model_caches, CliSessionEntry, CliSessionPool,
    DiscoveredHarness, DiscoveredLocalEngine, HarnessExecStyle, HarnessMcpConfig, HarnessSpec,
    InstallLaunchMode, LocalScanReport, LocalScanner, PrereqKind, ScanOptions,
};
pub use store::{
    constant_time_eq, current_euid, ensure_dir_0700, fill_csprng, generate_lease_id,
    generate_share_code, is_tmp_path, quarantine_corrupt_file_0600, read_file_0600,
    resolve_sovereign_config_dir, validate_secure_parent_dir, write_atomic_0600, zeroize_bytes,
    BrainStore, FileVault, SecretString, SecretVault, ZeroizingKey, MAX_BRAINS_FILE_BYTES,
    MAX_DEVICE_KEY_BYTES, MAX_VAULT_FILE_BYTES, SOVEREIGN_CONFIG_DIR_ENV, VAULT_HEADER_LEN,
    VAULT_MAGIC, VAULT_VERSION,
};
pub use sync_lease::{
    contains_local_path_fragment_str, decrypt_opaque_sync_payload, derive_device_sync_key,
    derive_sync_key, encrypt_opaque_sync_payload, generate_sync_nonce_hex, issue_share_lease,
    revoke_share_lease, sign_sync_hmac_hex, summarize_share_leases, verify_sync_hmac_hex,
    CapabilityLease, DeviceSyncTier, LeaseIssueRequest, LeaseRegistry, LeaseRegistryDoc,
    LeaseVerifyRequest, LwwStamp, ShareLeaseSummary, SyncEndpointView, SyncEnvelope,
    BRAIN_LEASE_SCHEMA, BRAIN_SYNC_SCHEMA, LEASE_REGISTRY_SCHEMA, MAX_LEASES_FILE_BYTES,
    SPINAL_SYNC_ENC_DOMAIN, SPINAL_SYNC_HMAC_DOMAIN, SPINAL_SYNC_SCHEMA,
};
pub use types::{
    canonical_brand_icon_id, epoch_now_ms, is_external_assistant_endpoint,
    is_external_assistant_provider, AccountSlot, AccountSlotStatus, AccountSlotSummary,
    BrainConfig, BrainEndpoint, BrainKind, BudgetPolicy, Capability, ExternalAgentGuardrail,
    LeaseBudgetCap, ModelBenchmark, ModelBenchmarkStatus, ModelInfo, NetworkRouteMode,
    ProviderReasoningParams, ReasoningEffort, ScenarioSlotKind, ScenarioSlots, TaskComplexity,
    BRAIN_CONFIG_SCHEMA,
};
