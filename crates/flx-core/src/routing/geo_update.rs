//! GeoIP/GeoSite silent bootstrap & periodic auto-update policy types (RSI #06 Serialize-only views).

use serde::{Deserialize, Serialize};

use crate::routing::geosite::{GeoPackSnapshot, GeoPackSource};

/// Default automatic GeoIP/GeoSite refresh cadence (24 hours).
pub const DEFAULT_GEO_UPDATE_INTERVAL_SECS: u64 = 86_400;
/// Minimum allowed refresh interval (5 minutes) to prevent tight fetch loops.
pub const MIN_GEO_UPDATE_INTERVAL_SECS: u64 = 300;
/// Maximum allowed refresh interval (30 days).
pub const MAX_GEO_UPDATE_INTERVAL_SECS: u64 = 30 * 86_400;

/// Configuration for automatic silent GeoIP/GeoSite bootstrap and periodic hot-reload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeoAutoUpdateConfig {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_sha256: Option<String>,
    #[serde(default = "default_geo_interval")]
    pub interval_secs: u64,
    #[serde(default = "default_geo_timeout")]
    pub timeout_secs: u64,
}

fn default_geo_interval() -> u64 {
    DEFAULT_GEO_UPDATE_INTERVAL_SECS
}

fn default_geo_timeout() -> u64 {
    15
}

impl Default for GeoAutoUpdateConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            pack_url: None,
            expected_sha256: None,
            interval_secs: DEFAULT_GEO_UPDATE_INTERVAL_SECS,
            timeout_secs: 15,
        }
    }
}

impl GeoAutoUpdateConfig {
    pub fn clamped_interval_secs(&self) -> u64 {
        self.interval_secs
            .clamp(MIN_GEO_UPDATE_INTERVAL_SECS, MAX_GEO_UPDATE_INTERVAL_SECS)
    }

    pub fn clamped_timeout_secs(&self) -> u64 {
        self.timeout_secs.clamp(2, 60)
    }
}

/// Outcome of a GeoIP/GeoSite bootstrap or periodic update cycle (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GeoUpdateOutcome {
    UpToDate,
    HotReloaded,
    DegradedToExisting,
}

/// Structured telemetry from a GeoIP/GeoSite update attempt (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GeoAutoUpdateReport {
    pub outcome: GeoUpdateOutcome,
    pub active_version: String,
    pub active_sha256: String,
    pub active_source: GeoPackSource,
    pub degraded_to_existing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub geoip_cidr_count: usize,
    pub geosite_domain_count: usize,
    pub checked_at_unix_secs: u64,
}

/// Pure deterministic decision helper for GeoIP/GeoSite silent bootstrap & periodic refresh.
#[derive(Debug)]
pub struct GeoAutoUpdatePolicy;

impl GeoAutoUpdatePolicy {
    /// Returns `true` when the local pack should be fetched from upstream:
    /// - `force == true` (manual one-click update), OR
    /// - active pack is still the compact `Builtin` starter pack (first-time silent bootstrap), OR
    /// - active disk pack is older than `interval_secs`.
    pub fn should_fetch(
        snap: &GeoPackSnapshot,
        now_unix_secs: u64,
        interval_secs: u64,
        force: bool,
    ) -> bool {
        if force || snap.source == GeoPackSource::Builtin {
            return true;
        }
        let clamped =
            interval_secs.clamp(MIN_GEO_UPDATE_INTERVAL_SECS, MAX_GEO_UPDATE_INTERVAL_SECS);
        now_unix_secs.saturating_sub(snap.updated_at_unix_secs) >= clamped
    }

    /// Build a non-blocking report when no fetch was needed or after a hot-reload / graceful fallback.
    pub fn build_report(
        outcome: GeoUpdateOutcome,
        snap: &GeoPackSnapshot,
        checked_at_unix_secs: u64,
        error: Option<String>,
    ) -> GeoAutoUpdateReport {
        let view = snap.status_view();
        GeoAutoUpdateReport {
            outcome,
            active_version: view.pack_version,
            active_sha256: view.sha256,
            active_source: view.source,
            degraded_to_existing: outcome == GeoUpdateOutcome::DegradedToExisting,
            error,
            geoip_cidr_count: view.geoip_cidr_count,
            geosite_domain_count: view.geosite_domain_count,
            checked_at_unix_secs,
        }
    }
}
