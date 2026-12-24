//! Typed Clash/Mihomo `proxy-groups` specs, non-0ms probe health, and decision views.

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::config::surge::SurgeProxyGroup;
use crate::diagnose::{NodeProbeResult, ProbeLatency};

const DEFAULT_TOLERANCE_MS: u64 = 50;
const DEFAULT_INTERVAL_SECS: u64 = 300;

/// Clash/Mihomo proxy-group strategy type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClashGroupStrategy {
    Select,
    UrlTest,
    Fallback,
    LoadBalance,
}

impl ClashGroupStrategy {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "select" => Some(Self::Select),
            "url-test" | "url_test" => Some(Self::UrlTest),
            "fallback" => Some(Self::Fallback),
            "load-balance" | "load_balance" => Some(Self::LoadBalance),
            _ => None,
        }
    }
}

/// Distribution strategy for Clash `load-balance` groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClashLoadBalanceStrategy {
    #[default]
    ConsistentHashing,
    RoundRobin,
}

impl ClashLoadBalanceStrategy {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "round-robin" | "round_robin" => Self::RoundRobin,
            _ => Self::ConsistentHashing,
        }
    }
}

/// Parsed Clash/Mihomo proxy group specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClashProxyGroupSpec {
    pub name: String,
    pub strategy: ClashGroupStrategy,
    pub members: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub use_providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_url: Option<String>,
    pub interval_secs: u64,
    pub tolerance_ms: u64,
    pub lb_strategy: ClashLoadBalanceStrategy,
    pub lazy: bool,
}

impl ClashProxyGroupSpec {
    pub fn from_surge_group(group: &SurgeProxyGroup) -> Option<Self> {
        let strategy = ClashGroupStrategy::parse(&group.strategy)?;
        let use_providers = group
            .options
            .get("use")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let interval_secs = group
            .options
            .get("interval")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(DEFAULT_INTERVAL_SECS);
        let tolerance_ms = group
            .options
            .get("tolerance")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(DEFAULT_TOLERANCE_MS);
        let lb_strategy = group
            .options
            .get("strategy")
            .map(|s| ClashLoadBalanceStrategy::parse(s))
            .unwrap_or_default();
        let lazy = group
            .options
            .get("lazy")
            .map(|s| !s.trim().eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        Some(Self {
            name: group.name.clone(),
            strategy,
            members: group.members.clone(),
            use_providers,
            test_url: group.options.get("url").cloned(),
            interval_secs,
            tolerance_ms,
            lb_strategy,
            lazy,
        })
    }
}

/// Per-node health & strictly non-zero real latency measurement (`>= 1 ms`; `0 ms` rejected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NodeProbeHealth {
    pub healthy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rtt_ms: Option<NonZeroU32>,
}

impl NodeProbeHealth {
    /// Construct a healthy measurement. Returns `None` if `rtt_ms == 0` (rejects fake `0 ms`).
    pub const fn reachable(rtt_ms: u32) -> Option<Self> {
        match NonZeroU32::new(rtt_ms) {
            Some(nz) => Some(Self {
                healthy: true,
                rtt_ms: Some(nz),
            }),
            None => None,
        }
    }

    pub const fn unhealthy() -> Self {
        Self {
            healthy: false,
            rtt_ms: None,
        }
    }

    pub const fn from_probe_latency(latency: ProbeLatency) -> Self {
        match latency {
            ProbeLatency::ReachableMs(nz) => Self {
                healthy: true,
                rtt_ms: Some(nz),
            },
            ProbeLatency::Untested | ProbeLatency::Timeout | ProbeLatency::Unreachable => {
                Self::unhealthy()
            }
        }
    }

    pub const fn rtt_ms(self) -> Option<u32> {
        match self.rtt_ms {
            Some(nz) => Some(nz.get()),
            None => None,
        }
    }
}

/// Convert `TcpLatencyProber` outputs directly into a `NodeProbeHealth` map.
pub fn build_probe_health_map(results: &[NodeProbeResult]) -> BTreeMap<String, NodeProbeHealth> {
    let mut map = BTreeMap::new();
    for r in results {
        let health = if r.skipped {
            NodeProbeHealth::unhealthy()
        } else {
            NodeProbeHealth::from_probe_latency(r.latency)
        };
        map.insert(r.node_name.clone(), health);
    }
    map
}

/// Read-only evaluation result from `ClashGroupEvaluator` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClashGroupDecision {
    pub group_name: String,
    pub strategy: ClashGroupStrategy,
    pub selected_outbound: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_rtt_ms: Option<u32>,
    pub kept_incumbent_by_tolerance: bool,
    pub candidate_count: usize,
    pub unhealthy_skipped: usize,
    pub resolved_chain: Vec<String>,
}
