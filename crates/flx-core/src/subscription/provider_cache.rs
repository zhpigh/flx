//! Compact `ProviderRefreshCache` for Clash/Mihomo `proxy-providers` & `rule-providers`.
//!
//! Supports `ETag` / `If-None-Match` (`304 Not Modified` with zero re-parsing), scheduled interval
//! hot-reload, confined `type: file` reads, fail-closed snapshot retention with sanitized
//! `ImportWarning`s (zero raw URL/token leakage), and live `RULE-SET` expansion.

use std::time::Instant;

use crate::config::OutboundNode;
use crate::config::clash_providers::{
    ClashProxyProvider, ClashRuleProvider, RuleProviderBehavior, parse_rule_provider_payload,
};
use crate::config::surge::SurgeRule;
use crate::routing::RouteRule;
use crate::subscription::provider_slot::{
    SlotTable, fetch_source_payload, maybe_persist_cache, normalize_target,
    parse_proxy_provider_tolerant,
};
pub use crate::subscription::provider_types::{
    MAX_CACHED_PROVIDERS, MAX_PROVIDER_RULE_PAYLOAD_BYTES, ProviderFetchError,
    ProviderHttpFetchConfig, ProviderHttpResponse, ProviderKind, ProviderRefreshOptions,
    ProviderRefreshOutcome, ProviderRefreshStatus, ProxyProviderSnapshot, RuleProviderSnapshot,
};

#[derive(Debug, Clone)]
struct ProxyPayload {
    nodes: Vec<OutboundNode>,
    skipped_nodes: usize,
}

#[derive(Debug, Clone)]
struct RulePayload {
    behavior: RuleProviderBehavior,
    target_outbound: String,
    rules: Vec<RouteRule>,
}

/// Bounded, ETag-aware hot-reload cache for Clash `proxy-providers` and `rule-providers`.
#[derive(Debug)]
pub struct ProviderRefreshCache {
    proxies: SlotTable<ProxyPayload>,
    rules: SlotTable<RulePayload>,
}

impl Default for ProviderRefreshCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderRefreshCache {
    pub fn new() -> Self {
        Self {
            proxies: SlotTable::new(ProviderKind::Proxy, |p| p.nodes.len()),
            rules: SlotTable::new(ProviderKind::Rule, |r| r.rules.len()),
        }
    }

    pub fn proxy_if_none_match(&self, name: &str) -> Option<&str> {
        self.proxies.etag(name)
    }

    pub fn rule_if_none_match(&self, name: &str) -> Option<&str> {
        self.rules.etag(name)
    }

    pub fn is_proxy_due(&self, name: &str, interval_secs: u64, now: Instant) -> bool {
        self.proxies.is_due(name, interval_secs, now)
    }

    pub fn is_rule_due(&self, name: &str, interval_secs: u64, now: Instant) -> bool {
        self.rules.is_due(name, interval_secs, now)
    }

    pub fn proxy_snapshot(&self, name: &str) -> Option<ProxyProviderSnapshot> {
        let s = self.proxies.entries.get(name)?;
        Some(ProxyProviderSnapshot {
            name: name.to_string(),
            etag: s.etag.clone(),
            revision: s.revision,
            parse_count: s.parse_count,
            not_modified_hits: s.not_modified_hits,
            consecutive_failures: s.consecutive_failures,
            interval_secs: s.interval_secs,
            nodes: s.payload.nodes.clone(),
            skipped_nodes: s.payload.skipped_nodes,
            warnings: s.warnings.clone(),
        })
    }

    pub fn rule_snapshot(&self, name: &str) -> Option<RuleProviderSnapshot> {
        let s = self.rules.entries.get(name)?;
        Some(RuleProviderSnapshot {
            name: name.to_string(),
            behavior: s.payload.behavior,
            target_outbound: s.payload.target_outbound.clone(),
            etag: s.etag.clone(),
            revision: s.revision,
            parse_count: s.parse_count,
            not_modified_hits: s.not_modified_hits,
            consecutive_failures: s.consecutive_failures,
            interval_secs: s.interval_secs,
            rules: s.payload.rules.clone(),
            warnings: s.warnings.clone(),
        })
    }

    pub fn proxy_provider_names(&self) -> Vec<String> {
        self.proxies.entries.keys().cloned().collect()
    }

    pub fn proxy_node_names(&self, name: &str) -> Vec<String> {
        self.proxies
            .entries
            .get(name)
            .map(|s| s.payload.nodes.iter().map(|n| n.name.clone()).collect())
            .unwrap_or_default()
    }

    pub fn all_proxy_nodes(&self) -> Vec<OutboundNode> {
        self.proxies
            .entries
            .iter()
            .flat_map(|(_, s)| s.payload.nodes.iter().cloned())
            .collect()
    }

    /// Expand Clash `rules:` including `RULE-SET,<provider>,<target>` references against live cache.
    pub fn expand_clash_rules_with_providers(&self, rules: &[SurgeRule]) -> Vec<RouteRule> {
        let mut out = Vec::new();
        for (idx, rule) in rules.iter().enumerate() {
            if rule.rule_type.eq_ignore_ascii_case("RULE-SET")
                && let Some(prov) = rule.pattern.as_deref()
                && let Some(slot) = self.rules.entries.get(prov)
            {
                let target = normalize_target(&rule.target);
                for (r_idx, rr) in slot.payload.rules.iter().enumerate() {
                    let mut cloned = rr.clone();
                    cloned.id = format!("ruleset:{prov}:{idx}:{r_idx}");
                    cloned.outbound = target.clone();
                    out.push(cloned);
                }
                continue;
            }
            if let Some(rr) = rule.to_route_rule(format!("clash:{idx}")) {
                out.push(rr);
            }
        }
        out
    }

    pub async fn refresh_proxy_provider(
        &mut self,
        provider: &ClashProxyProvider,
        opts: &ProviderRefreshOptions,
        force: bool,
    ) -> ProviderRefreshOutcome {
        self.refresh_proxy_provider_at(provider, opts, force, Instant::now())
            .await
    }

    pub async fn refresh_proxy_provider_at(
        &mut self,
        provider: &ClashProxyProvider,
        opts: &ProviderRefreshOptions,
        force: bool,
        now: Instant,
    ) -> ProviderRefreshOutcome {
        if !force && !self.is_proxy_due(&provider.name, provider.interval_secs, now) {
            return self.proxies.fresh(&provider.name);
        }
        let resp = fetch_source_payload(
            provider.source_type,
            provider.url.as_deref(),
            provider.path.as_deref(),
            self.proxy_if_none_match(&provider.name),
            opts.http,
            opts.cache_dir.as_deref(),
        )
        .await;
        self.apply_proxy_http_response(provider, resp, opts, now)
    }

    pub async fn refresh_rule_provider(
        &mut self,
        provider: &ClashRuleProvider,
        target_outbound: &str,
        opts: &ProviderRefreshOptions,
        force: bool,
    ) -> ProviderRefreshOutcome {
        self.refresh_rule_provider_at(provider, target_outbound, opts, force, Instant::now())
            .await
    }

    pub async fn refresh_rule_provider_at(
        &mut self,
        provider: &ClashRuleProvider,
        target_outbound: &str,
        opts: &ProviderRefreshOptions,
        force: bool,
        now: Instant,
    ) -> ProviderRefreshOutcome {
        if !force && !self.is_rule_due(&provider.name, provider.interval_secs, now) {
            return self.rules.fresh(&provider.name);
        }
        let mut cfg = opts.http;
        cfg.max_body_bytes = cfg.max_body_bytes.max(MAX_PROVIDER_RULE_PAYLOAD_BYTES);
        let resp = fetch_source_payload(
            provider.source_type,
            provider.url.as_deref(),
            provider.path.as_deref(),
            self.rule_if_none_match(&provider.name),
            cfg,
            opts.cache_dir.as_deref(),
        )
        .await;
        self.apply_rule_http_response(provider, target_outbound, resp, opts, now)
    }

    pub fn apply_proxy_http_response(
        &mut self,
        provider: &ClashProxyProvider,
        resp: Result<ProviderHttpResponse, ProviderFetchError>,
        opts: &ProviderRefreshOptions,
        now: Instant,
    ) -> ProviderRefreshOutcome {
        match resp {
            Err(e) => self.proxies.fail(&provider.name, e.safe_reason(), now),
            Ok(http) if http.status_code == 304 => {
                self.proxies
                    .record_304(&provider.name, http.etag.as_deref(), now)
            }
            Ok(http) if http.status_code == 200 => {
                let Ok(text) = std::str::from_utf8(&http.body) else {
                    return self.proxies.fail(
                        &provider.name,
                        "proxy-provider payload is not valid UTF-8".into(),
                        now,
                    );
                };
                match parse_proxy_provider_tolerant(text, opts) {
                    Ok((nodes, skipped_nodes, warnings)) => {
                        maybe_persist_cache(
                            opts.cache_dir.as_deref(),
                            provider.path.as_deref(),
                            provider.source_type,
                            &http.body,
                        );
                        self.proxies.commit(
                            &provider.name,
                            provider.interval_secs,
                            http.etag.as_deref(),
                            ProxyPayload {
                                nodes,
                                skipped_nodes,
                            },
                            warnings,
                            now,
                        )
                    }
                    Err(reason) => self.proxies.fail(&provider.name, reason, now),
                }
            }
            Ok(http) => self.proxies.fail(
                &provider.name,
                ProviderFetchError::UnexpectedStatus(http.status_code).safe_reason(),
                now,
            ),
        }
    }

    pub fn apply_rule_http_response(
        &mut self,
        provider: &ClashRuleProvider,
        target_outbound: &str,
        resp: Result<ProviderHttpResponse, ProviderFetchError>,
        opts: &ProviderRefreshOptions,
        now: Instant,
    ) -> ProviderRefreshOutcome {
        match resp {
            Err(e) => self.rules.fail(&provider.name, e.safe_reason(), now),
            Ok(http) if http.status_code == 304 => {
                self.rules
                    .record_304(&provider.name, http.etag.as_deref(), now)
            }
            Ok(http) if http.status_code == 200 => {
                let Ok(text) = std::str::from_utf8(&http.body) else {
                    return self.rules.fail(
                        &provider.name,
                        "rule-provider payload is not valid UTF-8".into(),
                        now,
                    );
                };
                match parse_rule_provider_payload(
                    &provider.name,
                    provider.behavior,
                    text,
                    target_outbound,
                ) {
                    Ok(rules) if !rules.is_empty() => {
                        maybe_persist_cache(
                            opts.cache_dir.as_deref(),
                            provider.path.as_deref(),
                            provider.source_type,
                            &http.body,
                        );
                        let payload = RulePayload {
                            behavior: provider.behavior,
                            target_outbound: normalize_target(target_outbound),
                            rules,
                        };
                        self.rules.commit(
                            &provider.name,
                            provider.interval_secs,
                            http.etag.as_deref(),
                            payload,
                            Vec::new(),
                            now,
                        )
                    }
                    Ok(_) => self.rules.fail(
                        &provider.name,
                        "rule-provider payload contained zero valid rules".into(),
                        now,
                    ),
                    Err(_) => self.rules.fail(
                        &provider.name,
                        "rule-provider payload failed validation or exceeded rule cap".into(),
                        now,
                    ),
                }
            }
            Ok(http) => self.rules.fail(
                &provider.name,
                ProviderFetchError::UnexpectedStatus(http.status_code).safe_reason(),
                now,
            ),
        }
    }
}
