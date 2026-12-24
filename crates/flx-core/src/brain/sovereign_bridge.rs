//! Thin `flx` bridge over `sovereign-brain-core` (`sovereign.brain.v1`).
//!
//! Delegates shared AI brain storage (`0600` `brains.json` + encrypted `vault.enc`),
//! local CLI & model engine scanning (`LocalScanner`), 6 cloud presets (`cloud_presets`),
//! and failover/budget/privacy fail-closed routing (`BrainRouter`) directly to
//! `sovereign-brain-core`, while `flx`'s sibling modules retain L1 cross-device sync,
//! zero-key lease tunnels, model-based routing, and wearable relay.

use std::path::PathBuf;

use serde::Serialize;
pub use sovereign_brain_core::{
    BRAIN_CONFIG_SCHEMA, BrainConfig, BrainEndpoint, BrainError as SovereignBrainError, BrainKind,
    BrainResolution, BrainRouter, BrainStore, BudgetLedger, BudgetPolicy, Capability, CloudPreset,
    CloudProtocol, ExternalAgentGuardrail, FileVault, LocalScanReport, LocalScanner,
    NetworkRouteMode, ResolveRequest, ScanOptions, ScenarioSlotKind, SecretString, SecretVault,
    TaskComplexity, cloud_presets, ensure_dir_0700, epoch_now_ms, find_cloud_preset,
    is_loopback_url, read_file_0600, resolve_sovereign_config_dir, validate_safe_cloud_url,
    write_atomic_0600,
};

/// Redacted summary of the shared `sovereign-brain-core` configuration (never exposes secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SharedBrainStatusSummary {
    pub schema: String,
    pub config_dir: String,
    pub brains_path: String,
    pub endpoint_count: usize,
    pub enabled_count: usize,
    pub local_endpoint_count: usize,
    pub cloud_endpoint_count: usize,
    pub external_agent_count: usize,
    pub cloud_preset_count: usize,
    pub has_active_endpoint: bool,
    pub privacy_fail_closed: bool,
}

/// Open the shared `sovereign-brain-core` store under `~/.config/sovereign/` (or `$SOVEREIGN_CONFIG_DIR`).
pub fn open_shared_brain_store() -> Result<BrainStore, SovereignBrainError> {
    BrainStore::open_default()
}

/// Open a `sovereign-brain-core` store rooted at an explicit directory (for isolated tests/daemons).
pub fn open_shared_brain_store_in(root_dir: PathBuf) -> BrainStore {
    BrainStore::open_dir(root_dir)
}

/// Load a redacted, secret-free summary of the shared `sovereign-brain-core` store.
pub fn summarize_shared_brain_store(
    store: &BrainStore,
) -> Result<SharedBrainStatusSummary, SovereignBrainError> {
    let cfg = store.load_config()?;
    let enabled_count = cfg.endpoints.iter().filter(|e| e.enabled).count();
    let local_endpoint_count = cfg
        .endpoints
        .iter()
        .filter(|e| matches!(e.kind, BrainKind::LocalTool))
        .count();
    let cloud_endpoint_count = cfg
        .endpoints
        .iter()
        .filter(|e| matches!(e.kind, BrainKind::CloudApi))
        .count();
    let external_agent_count = cfg
        .endpoints
        .iter()
        .filter(|e| matches!(e.kind, BrainKind::ExternalAgent))
        .count();
    Ok(SharedBrainStatusSummary {
        schema: BRAIN_CONFIG_SCHEMA.to_string(),
        config_dir: store.config_dir().display().to_string(),
        brains_path: store.brains_path().display().to_string(),
        endpoint_count: cfg.endpoints.len(),
        enabled_count,
        local_endpoint_count,
        cloud_endpoint_count,
        external_agent_count,
        cloud_preset_count: cloud_presets().len(),
        has_active_endpoint: cfg.primary_endpoint_id.is_some(),
        privacy_fail_closed: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_brain_store_presets_and_privacy_fail_closed_work() {
        let dir = std::env::temp_dir().join(format!(
            "flx-sovereign-brain-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = open_shared_brain_store_in(dir.clone());
        let presets = cloud_presets();
        assert!(presets.len() >= 6, "expected 6+ shared cloud presets");
        assert!(find_cloud_preset("openai").is_some());

        let mut cfg = BrainConfig::default();
        store.save_config(&cfg).expect("save 0600 brains.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(store.brains_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "brains.json must be strictly 0600");
        }

        // Fail-closed privacy: local_only request with no local endpoint MUST NOT leak to cloud
        let mut cloud_ep = sovereign_brain_core::build_cloud_endpoint(
            "openai",
            None,
            None,
            None,
            None,
            "openai_primary".to_string(),
            None,
            NetworkRouteMode::default(),
        )
        .unwrap();
        cloud_ep.enabled = true;
        cfg.endpoints.push(cloud_ep);
        store.save_config(&cfg).unwrap();

        let summary = summarize_shared_brain_store(&store).unwrap();
        assert_eq!(summary.schema, BRAIN_CONFIG_SCHEMA);
        assert_eq!(summary.endpoint_count, 1);
        assert_eq!(summary.cloud_endpoint_count, 1);
        assert!(summary.privacy_fail_closed);

        let ledger = BudgetLedger::in_memory(epoch_now_ms());
        let mut req = ResolveRequest::simple(Capability::Chat);
        req.local_only = true;
        assert!(
            BrainRouter::resolve(&cfg, &ledger, &req).is_err(),
            "local_only MUST fail closed instead of leaking to cloud endpoint"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
