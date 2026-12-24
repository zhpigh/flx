//! Clash/Mihomo `proxy-groups` strategy engine (`select` / `url-test` / `fallback` /
//! `load-balance`) integrated directly with `AdaptiveNodeScorer` and `AutoQuarantine`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::config::is_info_placeholder_name;
use crate::config::surge::SurgeProxyGroup;
use crate::routing::adaptive::{AdaptiveNodeScorer, CircuitStateKind};
use crate::vec_map::VecMap;

const MAX_GROUP_RESOLUTION_DEPTH: usize = 8;

/// Clash/Mihomo proxy group policy strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProxyGroupStrategy {
    Select,
    UrlTest,
    Fallback,
    LoadBalance,
}

impl ProxyGroupStrategy {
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

/// Distribution strategy for `load-balance` proxy groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LoadBalanceMode {
    #[default]
    ConsistentHashing,
    RoundRobin,
}

impl LoadBalanceMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "round-robin" | "round_robin" => Self::RoundRobin,
            _ => Self::ConsistentHashing,
        }
    }
}

/// Normalized Clash proxy group specification ready for runtime resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyGroupSpec {
    pub name: String,
    pub strategy: ProxyGroupStrategy,
    pub members: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub use_providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_url: Option<String>,
    pub interval_secs: u64,
    pub tolerance_ms: u64,
    pub lb_mode: LoadBalanceMode,
}

impl ProxyGroupSpec {
    /// Convert a parsed `SurgeProxyGroup` (produced by Clash or Surge import) into a typed spec.
    pub fn from_surge_group(group: &SurgeProxyGroup) -> Option<Self> {
        let strategy = ProxyGroupStrategy::parse(&group.strategy)?;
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
            .unwrap_or(300);
        let tolerance_ms = group
            .options
            .get("tolerance")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(50);
        let lb_mode = group
            .options
            .get("strategy")
            .map(|s| LoadBalanceMode::parse(s))
            .unwrap_or_default();
        Some(Self {
            name: group.name.clone(),
            strategy,
            members: group.members.clone(),
            use_providers,
            test_url: group.options.get("url").cloned(),
            interval_secs,
            tolerance_ms,
            lb_mode,
        })
    }
}

/// Read-only resolution decision returned by `ProxyGroupRouter` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProxyGroupDecision {
    pub group_name: String,
    pub strategy: ProxyGroupStrategy,
    pub selected_outbound: String,
    pub candidate_count: usize,
    pub quarantined_skipped: usize,
    pub resolved_chain: Vec<String>,
}

/// Stateful Clash `proxy-groups` router integrating `select`, `url-test`, `fallback`,
/// and `load-balance` with `AdaptiveNodeScorer` + `AutoQuarantine`.
#[derive(Debug, Default)]
pub struct ProxyGroupRouter {
    groups: VecMap<String, ProxyGroupSpec>,
    provider_members: VecMap<String, Vec<String>>,
    selected_overrides: VecMap<String, String>,
    rr_counter: AtomicU64,
}

impl ProxyGroupRouter {
    pub fn from_surge_groups(groups: &[SurgeProxyGroup]) -> Self {
        let mut map = VecMap::new();
        for g in groups {
            if let Some(spec) = ProxyGroupSpec::from_surge_group(g) {
                map.insert(spec.name.clone(), spec);
            }
        }
        Self {
            groups: map,
            provider_members: VecMap::new(),
            selected_overrides: VecMap::new(),
            rr_counter: AtomicU64::new(0),
        }
    }

    pub fn register_provider_nodes(
        &mut self,
        provider: impl Into<String>,
        node_names: Vec<String>,
    ) {
        self.provider_members.insert(provider.into(), node_names);
    }

    pub fn set_selected(&mut self, group_name: &str, member: impl Into<String>) -> bool {
        if self.groups.contains_key(group_name) {
            self.selected_overrides
                .insert(group_name.to_string(), member.into());
            true
        } else {
            false
        }
    }

    pub fn get(&self, group_name: &str) -> Option<&ProxyGroupSpec> {
        self.groups.get(group_name)
    }

    /// Resolve a target group name into a concrete healthy outbound using `AdaptiveNodeScorer`
    /// and `AutoQuarantine`. Handles nested groups with cycle detection.
    pub fn resolve_at(
        &self,
        group_name: &str,
        scorer: &AdaptiveNodeScorer,
        latency_cache: &HashMap<String, u64>,
        request_key: &str,
        now: Instant,
    ) -> Option<ProxyGroupDecision> {
        let mut chain = Vec::new();
        let mut current = group_name.to_string();
        let mut total_quarantined = 0usize;
        let mut last_candidates = 0usize;
        let top_strategy = self.groups.get(&current)?.strategy;

        for _ in 0..MAX_GROUP_RESOLUTION_DEPTH {
            let Some(spec) = self.groups.get(&current) else {
                return Some(ProxyGroupDecision {
                    group_name: group_name.to_string(),
                    strategy: top_strategy,
                    selected_outbound: current,
                    candidate_count: last_candidates,
                    quarantined_skipped: total_quarantined,
                    resolved_chain: chain,
                });
            };
            if chain.contains(&current) {
                return None;
            }
            chain.push(current.clone());

            let expanded = self.expand_members(spec);
            last_candidates = expanded.len();
            let (chosen, skipped_q) = self.pick_member_for_group(
                spec,
                &expanded,
                scorer,
                latency_cache,
                request_key,
                now,
            )?;
            total_quarantined += skipped_q;
            if self.groups.contains_key(&chosen) {
                current = chosen;
                continue;
            }
            return Some(ProxyGroupDecision {
                group_name: group_name.to_string(),
                strategy: top_strategy,
                selected_outbound: normalize_builtin(&chosen),
                candidate_count: last_candidates,
                quarantined_skipped: total_quarantined,
                resolved_chain: chain,
            });
        }
        None
    }

    fn expand_members(&self, spec: &ProxyGroupSpec) -> Vec<String> {
        let mut out = Vec::with_capacity(spec.members.len());
        for m in &spec.members {
            if !is_info_placeholder_name(m) && !out.contains(m) {
                out.push(m.clone());
            }
        }
        for prov in &spec.use_providers {
            if let Some(nodes) = self.provider_members.get(prov) {
                for n in nodes {
                    if !is_info_placeholder_name(n) && !out.contains(n) {
                        out.push(n.clone());
                    }
                }
            }
        }
        out
    }

    fn pick_member_for_group(
        &self,
        spec: &ProxyGroupSpec,
        candidates: &[String],
        scorer: &AdaptiveNodeScorer,
        latency_cache: &HashMap<String, u64>,
        request_key: &str,
        now: Instant,
    ) -> Option<(String, usize)> {
        if candidates.is_empty() {
            return None;
        }
        let quarantined_count = candidates
            .iter()
            .filter(|m| scorer.is_quarantined_at(m, now))
            .count();

        match spec.strategy {
            ProxyGroupStrategy::Select => {
                if let Some(ov) = self.selected_overrides.get(&spec.name)
                    && candidates.contains(ov)
                {
                    return Some((ov.clone(), 0));
                }
                Some((candidates[0].clone(), 0))
            }
            ProxyGroupStrategy::UrlTest => {
                let incumbent = self.selected_overrides.get(&spec.name).map(String::as_str);
                let ranked =
                    scorer.select_with_hysteresis_at(candidates, incumbent, latency_cache, now);
                ranked
                    .into_iter()
                    .next()
                    .map(|pick| (pick, quarantined_count))
            }
            ProxyGroupStrategy::Fallback => {
                for m in candidates {
                    if self.groups.contains_key(m) || is_builtin_member(m) {
                        return Some((m.clone(), quarantined_count));
                    }
                    let quarantined = scorer.is_quarantined_at(m, now);
                    let open = scorer.circuit_state_at(m, now) == CircuitStateKind::Open;
                    if !quarantined && !open {
                        return Some((m.clone(), quarantined_count));
                    }
                }
                let ranked = scorer.select_with_hysteresis_at(candidates, None, latency_cache, now);
                ranked
                    .into_iter()
                    .next()
                    .or_else(|| candidates.first().cloned())
                    .map(|pick| (pick, quarantined_count))
            }
            ProxyGroupStrategy::LoadBalance => {
                let healthy: Vec<&String> = candidates
                    .iter()
                    .filter(|m| {
                        self.groups.contains_key(*m)
                            || is_builtin_member(m)
                            || (!scorer.is_quarantined_at(m, now)
                                && scorer.circuit_state_at(m, now) != CircuitStateKind::Open)
                    })
                    .collect();
                let pool: Vec<&String> = if healthy.is_empty() {
                    candidates.iter().collect()
                } else {
                    healthy
                };
                let idx = match spec.lb_mode {
                    LoadBalanceMode::RoundRobin => {
                        (self.rr_counter.fetch_add(1, Ordering::Relaxed) as usize) % pool.len()
                    }
                    LoadBalanceMode::ConsistentHashing => {
                        (fnv1a_64(request_key.as_bytes()) as usize) % pool.len()
                    }
                };
                Some((pool[idx].clone(), quarantined_count))
            }
        }
    }
}

fn is_builtin_member(m: &str) -> bool {
    m.eq_ignore_ascii_case("DIRECT") || m.eq_ignore_ascii_case("REJECT")
}

fn normalize_builtin(m: &str) -> String {
    if m.eq_ignore_ascii_case("DIRECT") {
        "direct".to_string()
    } else if m.eq_ignore_ascii_case("REJECT") {
        "reject".to_string()
    } else {
        m.to_string()
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
