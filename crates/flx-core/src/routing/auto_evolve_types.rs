//! Value types, pure-integer scoring, and RSI #06 Serialize-only wire views for
//! `AutoEvolveRoutingEngine`.

use serde::Serialize;

use crate::config::is_reserved_outbound_name;
use crate::routing::RouteDecision;
use crate::routing::protocol_ladder_types::ProtocolTier;
use crate::safety::GuardrailError;
use crate::vec_map::VecMap;

pub const MAX_AUTO_EVOLVE_TARGETS: usize = 256;
pub const MAX_AUTO_EVOLVE_EXITS_PER_TARGET: usize = 16;
pub const DEFAULT_EVOLVE_RST_THRESHOLD: u32 = 2;
pub const DEFAULT_EVOLVE_LOSS_FAILOVER_BPS: u16 = 2_500;
pub const DEFAULT_EVOLVE_BASE_COOLDOWN_MS: u64 = 30_000;
pub const DEFAULT_EVOLVE_MAX_COOLDOWN_MS: u64 = 300_000;
pub const DEFAULT_EVOLVE_HYSTERESIS_MARGIN: u32 = 150;
pub const DEFAULT_EVOLVE_SWITCH_COOLDOWN_MS: u64 = 15_000;
pub const MAX_AUTO_EVOLVE_TTFB_MS: u32 = 60_000;
pub const MAX_AUTO_EVOLVE_LOSS_BPS: u16 = 10_000;
pub const MAX_AUTO_EVOLVE_RST_COUNT: u32 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoEvolveConfig {
    pub enabled: bool,
    pub max_targets: usize,
    pub rst_failover_threshold: u32,
    pub loss_failover_bps: u16,
    pub base_cooldown_ms: u64,
    pub max_cooldown_ms: u64,
    pub hysteresis_margin: u32,
    pub switch_cooldown_ms: u64,
    pub strict_hold: bool,
}

impl Default for AutoEvolveConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_targets: MAX_AUTO_EVOLVE_TARGETS,
            rst_failover_threshold: DEFAULT_EVOLVE_RST_THRESHOLD,
            loss_failover_bps: DEFAULT_EVOLVE_LOSS_FAILOVER_BPS,
            base_cooldown_ms: DEFAULT_EVOLVE_BASE_COOLDOWN_MS,
            max_cooldown_ms: DEFAULT_EVOLVE_MAX_COOLDOWN_MS,
            hysteresis_margin: DEFAULT_EVOLVE_HYSTERESIS_MARGIN,
            switch_cooldown_ms: DEFAULT_EVOLVE_SWITCH_COOLDOWN_MS,
            strict_hold: true,
        }
    }
}

impl AutoEvolveConfig {
    pub(crate) fn sanitized(self) -> Self {
        let base_cd = self.base_cooldown_ms.clamp(1_000, 300_000);
        let max_cd = self.max_cooldown_ms.clamp(base_cd, 3_600_000);
        Self {
            enabled: self.enabled,
            max_targets: self.max_targets.clamp(1, MAX_AUTO_EVOLVE_TARGETS),
            rst_failover_threshold: self.rst_failover_threshold.max(1),
            loss_failover_bps: self.loss_failover_bps.clamp(100, MAX_AUTO_EVOLVE_LOSS_BPS),
            base_cooldown_ms: base_cd,
            max_cooldown_ms: max_cd,
            hysteresis_margin: self.hysteresis_margin.min(5_000),
            switch_cooldown_ms: self.switch_cooldown_ms.min(300_000),
            strict_hold: self.strict_hold,
        }
    }

    pub(crate) fn compute_cooldown_ms(&self, strike: u32) -> u64 {
        let exp = strike.saturating_sub(1).min(5);
        self.base_cooldown_ms
            .saturating_mul(1u64 << exp)
            .min(self.max_cooldown_ms)
    }
}

/// Real data-plane observation fed into `AutoEvolveRoutingEngine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoEvolveObservation {
    pub target: String,
    pub exit_name: String,
    pub ladder_tier: ProtocolTier,
    pub ttfb_ms: u32,
    pub loss_bps: u16,
    pub rst_count: u32,
    pub dpi_intercepted: bool,
    pub now_ms: u64,
}

/// Candidate proxy exit and its anti-censorship protocol tier available for failover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoEvolveCandidate {
    pub exit_name: String,
    pub ladder_tier: ProtocolTier,
}

/// Read-only wire view of a single distilled routing preference (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutoEvolvePreferenceView {
    pub target: String,
    pub best_exit: String,
    pub ladder_tier: ProtocolTier,
    pub score: u32,
    pub ttfb_ms: u32,
    pub loss_bps: u16,
    pub rst_count: u64,
    pub dpi_hits: u32,
    pub sample_count: u64,
    pub switch_count: u64,
    pub failover_count: u64,
    pub strict_hold_active: bool,
    pub reason: String,
    pub updated_at: u64,
}

/// Result of recording a real observation (`route.evolve_observe`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutoEvolveObserveOutcome {
    pub target: String,
    pub observed_exit: String,
    pub best_exit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_exit: Option<String>,
    pub switched: bool,
    pub failover_triggered: bool,
    pub strict_hold_exhausted: bool,
    pub escaped_to_direct: bool,
    pub ladder_tier: ProtocolTier,
    pub escalated_tier: bool,
    pub score: u32,
    pub ttfb_ms: u32,
    pub loss_bps: u16,
    pub rst_count: u64,
    pub sample_count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cooldown_until_ms: Option<u64>,
    pub reason: String,
    pub updated_at: u64,
}

/// Full read-only status snapshot returned by `route.evolve_status` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutoEvolveStatusView {
    pub enabled: bool,
    pub strict_hold: bool,
    pub max_targets: usize,
    pub entry_count: usize,
    pub total_observations: u64,
    pub total_switches: u64,
    pub total_failovers: u64,
    pub preferences: Vec<AutoEvolvePreferenceView>,
}

/// Resolution result proving 0ms Human Explicit Rule absolute priority over auto-evolve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutoEvolveRouteDecision {
    pub outbound: String,
    pub base_decision: RouteDecision,
    pub evolve_applied: bool,
    pub yielded_to_human_rule: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evolved_target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ladder_tier: Option<ProtocolTier>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<u32>,
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
pub(crate) struct ExitStats {
    pub(crate) ladder_tier: ProtocolTier,
    pub(crate) ewma_ttfb_ms: u32,
    pub(crate) ewma_loss_bps: u16,
    pub(crate) total_rst_count: u64,
    pub(crate) consecutive_rsts: u32,
    pub(crate) dpi_hits: u32,
    pub(crate) strike_count: u32,
    pub(crate) sample_count: u64,
    pub(crate) score: u32,
    pub(crate) cooldown_until_ms: u64,
    pub(crate) updated_at: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct TargetEntry {
    pub(crate) best_exit: String,
    pub(crate) ladder_tier: ProtocolTier,
    pub(crate) score: u32,
    pub(crate) ttfb_ms: u32,
    pub(crate) loss_bps: u16,
    pub(crate) rst_count: u64,
    pub(crate) dpi_hits: u32,
    pub(crate) sample_count: u64,
    pub(crate) switch_count: u64,
    pub(crate) failover_count: u64,
    pub(crate) strict_hold_active: bool,
    pub(crate) last_switch_ms: u64,
    pub(crate) reason: String,
    pub(crate) updated_at: u64,
    pub(crate) last_touched_tick: u64,
    pub(crate) exits: VecMap<String, ExitStats>,
}

/// Pure-integer deterministic score (`0..=10_000`, higher is better, zero floats/randomness).
pub fn compute_auto_evolve_score(
    ttfb_ms: u32,
    loss_bps: u16,
    consecutive_rsts: u32,
    total_rst_count: u64,
    dpi_hits: u32,
) -> u32 {
    let ttfb_pen = ttfb_ms.min(5_000).saturating_mul(4) / 5;
    let loss_pen = u32::from(loss_bps.min(MAX_AUTO_EVOLVE_LOSS_BPS)).saturating_mul(3) / 5;
    let rst_pen = consecutive_rsts
        .min(10)
        .saturating_mul(900)
        .saturating_add((total_rst_count.min(20) as u32).saturating_mul(100));
    let dpi_pen = dpi_hits.min(10).saturating_mul(1_500);
    10_000u32.saturating_sub(
        ttfb_pen
            .saturating_add(loss_pen)
            .saturating_add(rst_pen)
            .saturating_add(dpi_pen),
    )
}

/// Parse an optional wire tier string into `ProtocolTier`.
pub fn parse_protocol_tier(raw: &str) -> Option<ProtocolTier> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "quic_high_throughput" | "quic" | "hysteria2" | "tuic" => {
            Some(ProtocolTier::QuicHighThroughput)
        }
        "stealth_tcp_utls" | "stealth" | "reality" | "utls" => Some(ProtocolTier::StealthTcpUtls),
        "covert_tunnel" | "covert" | "tunnel" => Some(ProtocolTier::CovertTunnel),
        "fallback" => Some(ProtocolTier::Fallback),
        _ => None,
    }
}

pub(crate) fn validate_exit_name(raw: &str, strict_hold: bool) -> Result<String, GuardrailError> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 128 || t.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "exit_name",
            "exit_name must be 1..=128 printable chars",
        ));
    }
    if t.eq_ignore_ascii_case("reject") || t.eq_ignore_ascii_case("block") {
        return Err(GuardrailError::invalid_argument(
            "exit_name",
            "auto-evolve cannot target reject/block",
        ));
    }
    if strict_hold && is_reserved_outbound_name(t) {
        return Err(GuardrailError::invalid_argument(
            "exit_name",
            "StrictHold forbids plaintext direct exit in auto-evolve pool",
        ));
    }
    Ok(t.to_string())
}

pub(crate) fn is_valid_proxy_candidate(name: &str, strict_hold: bool) -> bool {
    !name.trim().is_empty()
        && !name.eq_ignore_ascii_case("reject")
        && !name.eq_ignore_ascii_case("block")
        && (!strict_hold || !is_reserved_outbound_name(name))
}

pub(crate) fn ewma_u32(prev: u32, sample: u32) -> u32 {
    ((u64::from(prev) * 3 + u64::from(sample) + 2) / 4).max(1) as u32
}

pub(crate) fn ewma_u16(prev: u16, sample: u16) -> u16 {
    ((u32::from(prev) * 3 + u32::from(sample) + 2) / 4).min(u32::from(MAX_AUTO_EVOLVE_LOSS_BPS))
        as u16
}
