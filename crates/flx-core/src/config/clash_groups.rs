//! Clash/Mihomo `proxy-groups` evaluator (`select`, `url-test` with `tolerance` hysteresis +
//! strict non-0ms latency, `fallback`, and `load-balance` with `round-robin` and
//! `consistent-hashing`).

use std::collections::BTreeMap;

pub use crate::config::clash_group_types::{
    ClashGroupDecision, ClashGroupStrategy, ClashLoadBalanceStrategy, ClashProxyGroupSpec,
    NodeProbeHealth, build_probe_health_map,
};
use crate::config::is_info_placeholder_name;
use crate::config::surge::SurgeProxyGroup;
use crate::subscription::provider_cache::ProviderRefreshCache;
use crate::vec_map::VecMap;

const MAX_GROUP_RESOLUTION_DEPTH: usize = 8;
const CONSISTENT_HASH_VNODES: u32 = 16;

/// Stateful evaluator for Clash/Mihomo `select`, `url-test`, `fallback`, and `load-balance`.
#[derive(Debug, Default)]
pub struct ClashGroupEvaluator {
    groups: VecMap<String, ClashProxyGroupSpec>,
    provider_members: VecMap<String, Vec<String>>,
    selected_overrides: VecMap<String, String>,
    url_test_incumbents: VecMap<String, String>,
    rr_counters: VecMap<String, usize>,
}

impl ClashGroupEvaluator {
    pub fn from_surge_groups(groups: &[SurgeProxyGroup]) -> Self {
        let mut map = VecMap::new();
        for g in groups {
            if let Some(spec) = ClashProxyGroupSpec::from_surge_group(g) {
                map.insert(spec.name.clone(), spec);
            }
        }
        Self {
            groups: map,
            provider_members: VecMap::new(),
            selected_overrides: VecMap::new(),
            url_test_incumbents: VecMap::new(),
            rr_counters: VecMap::new(),
        }
    }

    pub fn get(&self, group_name: &str) -> Option<&ClashProxyGroupSpec> {
        self.groups.get(group_name)
    }

    pub fn register_provider_nodes(
        &mut self,
        provider: impl Into<String>,
        node_names: Vec<String>,
    ) {
        self.provider_members.insert(provider.into(), node_names);
    }

    pub fn sync_provider_cache(&mut self, cache: &ProviderRefreshCache) {
        for prov in cache.proxy_provider_names() {
            let names = cache.proxy_node_names(&prov);
            self.provider_members.insert(prov, names);
        }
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

    pub fn set_url_test_incumbent(&mut self, group_name: &str, member: impl Into<String>) -> bool {
        if self.groups.contains_key(group_name) {
            self.url_test_incumbents
                .insert(group_name.to_string(), member.into());
            true
        } else {
            false
        }
    }

    pub fn url_test_incumbent(&self, group_name: &str) -> Option<&str> {
        self.url_test_incumbents.get(group_name).map(String::as_str)
    }

    /// Evaluate a group into a concrete outbound, resolving nested groups with cycle protection.
    pub fn evaluate(
        &mut self,
        group_name: &str,
        health: &BTreeMap<String, NodeProbeHealth>,
        target_host: &str,
    ) -> Option<ClashGroupDecision> {
        let top_strategy = self.groups.get(group_name)?.strategy;
        let mut chain = Vec::new();
        let mut current = group_name.to_string();
        let mut total_unhealthy = 0usize;
        let mut kept_by_tol = false;
        let mut last_candidates = 0usize;
        let mut last_rtt = None;

        for _ in 0..MAX_GROUP_RESOLUTION_DEPTH {
            let Some(spec) = self.groups.get(&current).cloned() else {
                return Some(ClashGroupDecision {
                    group_name: group_name.to_string(),
                    strategy: top_strategy,
                    selected_outbound: normalize_builtin(&current),
                    selected_rtt_ms: last_rtt,
                    kept_incumbent_by_tolerance: kept_by_tol,
                    candidate_count: last_candidates,
                    unhealthy_skipped: total_unhealthy,
                    resolved_chain: chain,
                });
            };
            if chain.contains(&current) {
                return None;
            }
            chain.push(current.clone());

            let candidates = self.expand_members(&spec);
            last_candidates = candidates.len();
            let (chosen, rtt, kept, skipped) =
                self.pick_member(&spec, &candidates, health, target_host)?;
            total_unhealthy += skipped;
            kept_by_tol |= kept;
            last_rtt = rtt;

            if self.groups.contains_key(&chosen) {
                current = chosen;
                continue;
            }
            return Some(ClashGroupDecision {
                group_name: group_name.to_string(),
                strategy: top_strategy,
                selected_outbound: normalize_builtin(&chosen),
                selected_rtt_ms: last_rtt,
                kept_incumbent_by_tolerance: kept_by_tol,
                candidate_count: last_candidates,
                unhealthy_skipped: total_unhealthy,
                resolved_chain: chain,
            });
        }
        None
    }

    fn expand_members(&self, spec: &ClashProxyGroupSpec) -> Vec<String> {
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

    fn pick_member(
        &mut self,
        spec: &ClashProxyGroupSpec,
        candidates: &[String],
        health: &BTreeMap<String, NodeProbeHealth>,
        target_host: &str,
    ) -> Option<(String, Option<u32>, bool, usize)> {
        if candidates.is_empty() {
            return None;
        }
        let unhealthy_count = candidates
            .iter()
            .filter(|m| !self.is_member_healthy(m, health))
            .count();

        match spec.strategy {
            ClashGroupStrategy::Select => {
                let pick = self
                    .selected_overrides
                    .get(&spec.name)
                    .filter(|ov| candidates.contains(ov))
                    .cloned()
                    .unwrap_or_else(|| candidates[0].clone());
                let rtt = health.get(&pick).and_then(|h| h.rtt_ms());
                Some((pick, rtt, false, 0))
            }
            ClashGroupStrategy::UrlTest => {
                let measured: Vec<(&String, u32)> = candidates
                    .iter()
                    .filter_map(|m| {
                        let h = health.get(m)?;
                        h.healthy.then_some((m, h.rtt_ms()?))
                    })
                    .collect();
                if let Some(&(best_name, best_rtt)) = measured.iter().min_by_key(|(_, r)| *r) {
                    if let Some(inc) = self.url_test_incumbents.get(&spec.name)
                        && let Some(&(_, inc_rtt)) = measured.iter().find(|(n, _)| *n == inc)
                        && u64::from(inc_rtt)
                            <= u64::from(best_rtt).saturating_add(spec.tolerance_ms)
                    {
                        return Some((inc.clone(), Some(inc_rtt), true, unhealthy_count));
                    }
                    self.url_test_incumbents
                        .insert(spec.name.clone(), best_name.clone());
                    return Some((best_name.clone(), Some(best_rtt), false, unhealthy_count));
                }
                let fallback = candidates
                    .iter()
                    .find(|m| self.is_member_healthy(m, health))
                    .unwrap_or(&candidates[0]);
                Some((fallback.clone(), None, false, unhealthy_count))
            }
            ClashGroupStrategy::Fallback => {
                let pick = candidates
                    .iter()
                    .find(|m| self.is_member_healthy(m, health))
                    .unwrap_or(&candidates[0]);
                let rtt = health.get(pick).and_then(|h| h.rtt_ms());
                Some((pick.clone(), rtt, false, unhealthy_count))
            }
            ClashGroupStrategy::LoadBalance => {
                let healthy: Vec<&String> = candidates
                    .iter()
                    .filter(|m| self.is_member_healthy(m, health))
                    .collect();
                let pool: Vec<&String> = if healthy.is_empty() {
                    candidates.iter().collect()
                } else {
                    healthy
                };
                let pick = match spec.lb_strategy {
                    ClashLoadBalanceStrategy::RoundRobin => {
                        let counter = self.rr_counters.entry(spec.name.clone()).or_insert(0);
                        let chosen = pool[*counter % pool.len()].clone();
                        *counter = counter.wrapping_add(1);
                        chosen
                    }
                    ClashLoadBalanceStrategy::ConsistentHashing => {
                        consistent_hash_pick(&pool, target_host).to_string()
                    }
                };
                let rtt = health.get(&pick).and_then(|h| h.rtt_ms());
                Some((pick, rtt, false, unhealthy_count))
            }
        }
    }

    fn is_member_healthy(&self, m: &str, health: &BTreeMap<String, NodeProbeHealth>) -> bool {
        if self.groups.contains_key(m) || is_builtin_member(m) {
            return true;
        }
        health.get(m).is_none_or(|h| h.healthy)
    }
}

fn consistent_hash_pick<'a>(pool: &[&'a String], target_host: &str) -> &'a str {
    if pool.len() == 1 {
        return pool[0].as_str();
    }
    let normalized = target_host
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let key_hash = fnv1a_64(normalized.as_bytes());
    let mut ring: Vec<(u64, &str)> =
        Vec::with_capacity(pool.len() * CONSISTENT_HASH_VNODES as usize);
    for &member in pool {
        for vnode in 0..CONSISTENT_HASH_VNODES {
            let label = format!("{member}#{vnode}");
            ring.push((fnv1a_64(label.as_bytes()), member.as_str()));
        }
    }
    crate::compact_sort_by(&mut ring, |a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    let pos = ring.partition_point(|(h, _)| *h < key_hash);
    ring[pos % ring.len()].1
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
