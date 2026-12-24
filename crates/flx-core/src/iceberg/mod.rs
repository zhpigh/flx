//! `flx` integration with the shared `sovereign-config-core` (`sovereign.dual-iceberg.v1`) crate.
//!
//! Strictly isolated to `AppId::Flx` (`~/.config/sovereign/apps/flx/config.json` & `audit.jsonl`),
//! never writing or auto-linking `~/.config/sovereign/prefs.json` or any sibling app directory.
//! Zero reimplementation: 100% reuses `sovereign-config-core` for schema validation, R0-R3
//! local content-hash confirmation tokens, `0600` atomic storage, and append-only `audit.jsonl`.

pub mod schema;

use std::path::PathBuf;

pub use schema::{flx_config_schema, resolve_flx_key};

/// Canonical key constants for core `flx` settings.
pub const KEY_LANGUAGE: &str = "general.language";
pub const KEY_THEME: &str = "general.theme";
pub const KEY_MODE: &str = "routing.mode";
pub const KEY_EXIT_OUTBOUND: &str = "routing.exit_outbound";
pub const KEY_MIXED_PORT: &str = "inbound.mixed_port";
pub const KEY_TUN_ENABLED: &str = "capture.tun_enabled";
pub const KEY_KILL_SWITCH: &str = "safety.kill_switch";
pub const KEY_FAKE_IP: &str = "dns.fake_ip";
pub const KEY_SNIFFING: &str = "routing.sniffing";
pub const KEY_STRICT_HOLD: &str = "routing.strict_hold";
pub const KEY_DNS_FALLBACK: &str = "dns.fallback_enabled";
pub const KEY_AUTO_UPDATE_GEO: &str = "routing.auto_update_geo";
pub const KEY_GEO_INTERVAL_HOURS: &str = "routing.geo_update_interval_hours";
pub const KEY_DNS_CACHE_TTL: &str = "dns.cache_ttl_secs";
pub const KEY_DNS_IPV6: &str = "dns.ipv6_enabled";
pub const KEY_HEAL_AUTO_FAILOVER: &str = "heal.auto_failover";
pub const KEY_HEAL_PROBE_TIMEOUT_MS: &str = "heal.probe_timeout_ms";
pub const KEY_INBOUND_IDLE_TIMEOUT: &str = "inbound.idle_timeout_secs";
pub const KEY_WIFI_GUARD: &str = "privacy.wifi_guard_enabled";
pub const KEY_DEADMAN_WINDOW_SEC: &str = "safety.deadman_window_sec";
pub use sovereign_config_core::{
    Actor as IcebergActor, ActorKind as IcebergActorKind, AppId, AppScope, ApplyMode, ApplyReceipt,
    ApplySubscriber, AuditEntry as IcebergAuditEntry, AuditFilter, AuditStatus, CapabilityKind,
    CapabilitySpec, ConfigBus, ConfigError as IcebergConfigError, ConfigOp, ConfigSchema,
    ConfigSnapshot, ConfirmGate, DualIcebergEngine, IcebergTier, LocalConfirmToken, OverrideMeta,
    PendingDeadManSwitch, PreviewBatch, RiskLevel, SchemaValidationReport, SearchHit,
    UndoConfigReceipt, ValueType, canonical_ops_hash,
};

/// Opens a [`DualIcebergEngine`] strictly scoped to `AppId::Flx` under the default
/// `~/.config/sovereign/apps/flx/` (or `$SOVEREIGN_CONFIG_DIR/apps/flx/`).
pub fn open_flx_config_engine() -> Result<DualIcebergEngine, IcebergConfigError> {
    let scope = AppScope::open_default(AppId::Flx)?;
    DualIcebergEngine::open(scope, flx_config_schema())
}

/// Opens a [`DualIcebergEngine`] strictly scoped to `AppId::Flx` rooted at an explicit
/// sovereign config directory (`<root_dir>/apps/flx/`), ideal for isolated daemon & E2E tests.
pub fn open_flx_config_engine_in(
    root_dir: PathBuf,
) -> Result<DualIcebergEngine, IcebergConfigError> {
    let scope = AppScope::in_root(AppId::Flx, root_dir);
    DualIcebergEngine::open(scope, flx_config_schema())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn flx_schema_passes_completeness_and_iceberg_tier_ratios() {
        let schema = flx_config_schema();
        assert_eq!(schema.app(), AppId::Flx);
        let report = schema.validate().expect("flx schema must validate 100%");
        assert!(report.valid);
        assert_eq!(report.restart_required_count, 0);
        assert_eq!(report.total_specs, 20);

        let l1_count = schema
            .specs()
            .iter()
            .filter(|s| s.tier == IcebergTier::L1)
            .count();
        let l3_count = schema
            .specs()
            .iter()
            .filter(|s| s.tier == IcebergTier::L3)
            .count();
        assert_eq!(l1_count, 4, "L1 must be strictly 20% (4/20)");
        assert_eq!(l3_count, 16, "L3 must be 80% (16/20)");

        assert_eq!(
            schema.get(KEY_EXIT_OUTBOUND).unwrap().confirm_window_sec,
            15
        );
        assert_eq!(
            schema.get(KEY_MIXED_PORT).unwrap().apply_mode,
            ApplyMode::Rebind
        );
        assert_eq!(
            schema.get(KEY_TUN_ENABLED).unwrap().apply_mode,
            ApplyMode::WorkerDrain
        );
        assert_eq!(
            schema.get(KEY_KILL_SWITCH).unwrap().risk_level,
            RiskLevel::R3
        );
    }

    #[test]
    fn short_aliases_and_bilingual_search_work() {
        assert_eq!(resolve_flx_key(" mixed_port "), KEY_MIXED_PORT);
        assert_eq!(resolve_flx_key("language"), KEY_LANGUAGE);
        assert_eq!(resolve_flx_key("exit_outbound"), KEY_EXIT_OUTBOUND);
        assert_eq!(resolve_flx_key("dns_fallback_enabled"), KEY_DNS_FALLBACK);
        assert_eq!(resolve_flx_key("unknown_key"), "unknown_key");

        let schema = flx_config_schema();
        let zh_hits = schema.search("端口", None, 5);
        assert_eq!(zh_hits[0].key, KEY_MIXED_PORT);
        let en_hits = schema.search("kill_switch", None, 5);
        assert_eq!(en_hits[0].key, KEY_KILL_SWITCH);
    }

    #[test]
    fn physical_isolation_writes_only_apps_flx_never_prefs_or_siblings() {
        let dir = std::env::temp_dir().join(format!(
            "flx-iceberg-iso-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let engine = open_flx_config_engine_in(dir.clone()).expect("open engine");
        let actor = IcebergActor::human("unit");
        engine
            .config_apply(
                &[ConfigOp::set(KEY_THEME, json!("dark"))],
                "test isolation",
                &actor,
                false,
                None,
            )
            .expect("apply R0 theme");

        let flx_dir = dir.join("apps/flx");
        let cfg_path = flx_dir.join("config.json");
        let audit_path = flx_dir.join("audit.jsonl");
        assert!(cfg_path.is_file());
        assert!(audit_path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = std::fs::metadata(&flx_dir).unwrap().permissions().mode() & 0o777;
            let cfg_mode = std::fs::metadata(&cfg_path).unwrap().permissions().mode() & 0o777;
            let audit_mode = std::fs::metadata(&audit_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700, "apps/flx dir must be strictly 0700");
            assert_eq!(
                cfg_mode, 0o600,
                "apps/flx/config.json must be strictly 0600"
            );
            assert_eq!(
                audit_mode, 0o600,
                "apps/flx/audit.jsonl must be strictly 0600"
            );
        }
        assert!(
            !dir.join("prefs.json").exists(),
            "must never write shared prefs.json"
        );
        for other in ["ori", "emo", "mgo", "sen", "jvs"] {
            assert!(
                !dir.join("apps").join(other).exists(),
                "must never touch sibling app {other}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
