//! Wave 73 bounded DNS cache maintenance & anti-poisoning inspection extensions on
//! [`UnifiedDnsEngine`].

use std::net::IpAddr;

use crate::dns::cache::normalize_dns_host;
use crate::dns::engine::UnifiedDnsEngine;
use crate::dns::types::DnsUpstreamRoute;
use crate::dns::watchdog::DnsAnomalyKind;
use crate::safety::GuardrailError;

impl UnifiedDnsEngine {
    /// Evict expired response cache entries and return the number evicted.
    pub fn purge_expired_cache(&self) -> u64 {
        self.state
            .write()
            .map(|mut st| st.cache.purge_expired())
            .unwrap_or(0)
    }

    /// Flush a single normalized domain entry from the bounded DNS response cache.
    pub fn flush_cache_domain(&self, domain: &str) -> Result<usize, GuardrailError> {
        let canonical = normalize_dns_host(domain)?;
        if let Ok(mut st) = self.state.write() {
            let removed = st.cache.remove_domain(&canonical);
            st.cache_flushes = st.cache_flushes.saturating_add(1);
            return Ok(removed);
        }
        Ok(0)
    }

    /// Flush all cached entries matching `suffix` or `*.<suffix>` (e.g. a circle's `.flx` suffix).
    pub fn flush_cache_suffix(&self, suffix: &str) -> usize {
        let canonical = suffix.trim().trim_matches('.').to_ascii_lowercase();
        if canonical.is_empty() {
            return 0;
        }
        if let Ok(mut st) = self.state.write() {
            let removed = st.cache.remove_suffix(&canonical);
            st.cache_flushes = st.cache_flushes.saturating_add(1);
            return removed;
        }
        0
    }

    /// Record blocked poisoned DNS answers in the engine counters.
    pub fn record_poison_blocked(&self, count: u64) {
        if count > 0
            && let Ok(mut st) = self.state.write()
        {
            st.poison_blocked = st.poison_blocked.saturating_add(count);
        }
    }

    /// Return the active upstream list for a given [`DnsUpstreamRoute`].
    pub fn effective_upstreams(&self, route: DnsUpstreamRoute) -> Vec<String> {
        self.upstreams_for_route(route)
    }

    /// Inspect an answer IP for poisoning/bogon/NAT64/Fake-IP anomalies without mutating
    /// upstream failover state.
    pub fn inspect_answer_ip(&self, ip: IpAddr, expect_public: bool) -> Option<DnsAnomalyKind> {
        self.watchdog.inspect_answer(ip, expect_public)
    }
}
