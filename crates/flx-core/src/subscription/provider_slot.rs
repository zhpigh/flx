//! Internal bounded slot table shared by `ProviderRefreshCache` for proxy and rule providers.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::config::OutboundNode;
use crate::config::clash_providers::{
    ProviderSourceType, ensure_confined_provider_parent_dirs, resolve_confined_provider_path,
};
use crate::config::persistence::{read_regular_file_nofollow_bounded, write_atomic_file_no_backup};
use crate::subscription::guard::validate_and_sanitize_node_with_loopback;
use crate::subscription::import_subscription_with_options;
use crate::subscription::provider_http::fetch_provider_http_conditional;
use crate::subscription::provider_types::{
    MAX_CACHED_PROVIDERS, ProviderFetchError, ProviderHttpFetchConfig, ProviderHttpResponse,
    ProviderKind, ProviderRefreshOptions, ProviderRefreshOutcome, ProviderRefreshStatus,
    sanitize_http_validator,
};
use crate::subscription::warnings::{
    ImportWarning, ImportWarningCode, classify_node_error, push_import_warning,
    safe_warning_node_name,
};
use crate::vec_map::VecMap;

#[derive(Debug, Clone)]
pub(crate) struct CacheSlot<T> {
    pub etag: Option<String>,
    pub last_checked_at: Instant,
    pub revision: u64,
    pub parse_count: u64,
    pub not_modified_hits: u64,
    pub consecutive_failures: u32,
    pub interval_secs: u64,
    pub payload: T,
    pub warnings: Vec<ImportWarning>,
}

pub(crate) struct SlotTable<T> {
    kind: ProviderKind,
    pub entries: VecMap<String, CacheSlot<T>>,
    item_len: fn(&T) -> usize,
}

impl<T: std::fmt::Debug> std::fmt::Debug for SlotTable<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlotTable")
            .field("kind", &self.kind)
            .field("entries", &self.entries)
            .finish()
    }
}

impl<T> SlotTable<T> {
    pub fn new(kind: ProviderKind, item_len: fn(&T) -> usize) -> Self {
        Self {
            kind,
            entries: VecMap::new(),
            item_len,
        }
    }

    pub fn is_due(&self, name: &str, interval_secs: u64, now: Instant) -> bool {
        self.entries.get(name).is_none_or(|s| {
            now.saturating_duration_since(s.last_checked_at) >= Duration::from_secs(interval_secs)
        })
    }

    pub fn etag(&self, name: &str) -> Option<&str> {
        self.entries.get(name)?.etag.as_deref()
    }

    pub fn fresh(&self, name: &str) -> ProviderRefreshOutcome {
        let s = self.entries.get(name);
        ProviderRefreshOutcome {
            provider_name: name.to_string(),
            kind: self.kind,
            status: ProviderRefreshStatus::FreshCached,
            revision: s.map(|x| x.revision).unwrap_or(0),
            parse_count: s.map(|x| x.parse_count).unwrap_or(0),
            not_modified_hits: s.map(|x| x.not_modified_hits).unwrap_or(0),
            item_count: s.map(|x| (self.item_len)(&x.payload)).unwrap_or(0),
            etag: s.and_then(|x| x.etag.clone()),
            warnings: Vec::new(),
        }
    }

    pub fn record_304(
        &mut self,
        name: &str,
        etag: Option<&str>,
        now: Instant,
    ) -> ProviderRefreshOutcome {
        if let Some(s) = self.entries.get_mut(name) {
            s.last_checked_at = now;
            s.not_modified_hits = s.not_modified_hits.saturating_add(1);
            s.consecutive_failures = 0;
            if let Some(et) = etag.and_then(sanitize_http_validator) {
                s.etag = Some(et);
            }
            return ProviderRefreshOutcome {
                provider_name: name.to_string(),
                kind: self.kind,
                status: ProviderRefreshStatus::NotModified,
                revision: s.revision,
                parse_count: s.parse_count,
                not_modified_hits: s.not_modified_hits,
                item_count: (self.item_len)(&s.payload),
                etag: s.etag.clone(),
                warnings: Vec::new(),
            };
        }
        self.fail(
            name,
            "received HTTP 304 without existing cached snapshot".into(),
            now,
        )
    }

    pub fn commit(
        &mut self,
        name: &str,
        interval_secs: u64,
        raw_etag: Option<&str>,
        payload: T,
        warnings: Vec<ImportWarning>,
        now: Instant,
    ) -> ProviderRefreshOutcome {
        let (prev_rev, prev_p, prev_304) = self
            .entries
            .get(name)
            .map(|s| (s.revision, s.parse_count, s.not_modified_hits))
            .unwrap_or((0, 0, 0));
        if !self.entries.contains_key(name) && self.entries.len() >= MAX_CACHED_PROVIDERS {
            return self.fail(name, "provider cache capacity limit reached".into(), now);
        }
        let etag = raw_etag.and_then(sanitize_http_validator);
        let item_count = (self.item_len)(&payload);
        let revision = prev_rev.saturating_add(1);
        let parse_count = prev_p.saturating_add(1);
        self.entries.insert(
            name.to_string(),
            CacheSlot {
                etag: etag.clone(),
                last_checked_at: now,
                revision,
                parse_count,
                not_modified_hits: prev_304,
                consecutive_failures: 0,
                interval_secs,
                payload,
                warnings: warnings.clone(),
            },
        );
        ProviderRefreshOutcome {
            provider_name: name.to_string(),
            kind: self.kind,
            status: ProviderRefreshStatus::Updated,
            revision,
            parse_count,
            not_modified_hits: prev_304,
            item_count,
            etag,
            warnings,
        }
    }

    pub fn fail(&mut self, name: &str, reason: String, now: Instant) -> ProviderRefreshOutcome {
        let warn = ImportWarning::sanitized(
            ImportWarningCode::ProviderRefreshFailed,
            0,
            Some(name),
            reason,
        );
        if let Some(s) = self.entries.get_mut(name) {
            s.last_checked_at = now;
            s.consecutive_failures = s.consecutive_failures.saturating_add(1);
            s.warnings = vec![warn.clone()];
            return ProviderRefreshOutcome {
                provider_name: name.to_string(),
                kind: self.kind,
                status: ProviderRefreshStatus::DegradedRetained,
                revision: s.revision,
                parse_count: s.parse_count,
                not_modified_hits: s.not_modified_hits,
                item_count: (self.item_len)(&s.payload),
                etag: s.etag.clone(),
                warnings: vec![warn],
            };
        }
        ProviderRefreshOutcome {
            provider_name: name.to_string(),
            kind: self.kind,
            status: ProviderRefreshStatus::Failed,
            revision: 0,
            parse_count: 0,
            not_modified_hits: 0,
            item_count: 0,
            etag: None,
            warnings: vec![warn],
        }
    }
}

pub(crate) async fn fetch_source_payload(
    source_type: ProviderSourceType,
    url_opt: Option<&str>,
    rel_path: Option<&str>,
    if_none_match: Option<&str>,
    http_cfg: ProviderHttpFetchConfig,
    cache_dir: Option<&Path>,
) -> Result<ProviderHttpResponse, ProviderFetchError> {
    match source_type {
        ProviderSourceType::Http => {
            let url = url_opt
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(ProviderFetchError::InvalidUrl("missing provider URL"))?;
            fetch_provider_http_conditional(url, if_none_match, &http_cfg).await
        }
        ProviderSourceType::File => {
            let dir = cache_dir.ok_or(ProviderFetchError::InvalidUrl(
                "file provider requires cache_dir",
            ))?;
            let rel = rel_path.ok_or(ProviderFetchError::InvalidUrl(
                "file provider requires path",
            ))?;
            let path = resolve_confined_provider_path(dir, rel)
                .map_err(|_| ProviderFetchError::InvalidUrl("unsafe file provider path"))?;
            let body = read_regular_file_nofollow_bounded(&path, http_cfg.max_body_bytes as u64)
                .map_err(|_| ProviderFetchError::IoFailed)?;
            let digest = format!("\"{}\"", blake3::hash(&body).to_hex());
            if if_none_match.is_some_and(|et| et == digest) {
                return Ok(ProviderHttpResponse {
                    status_code: 304,
                    etag: Some(digest),
                    last_modified: None,
                    body: Vec::new(),
                });
            }
            Ok(ProviderHttpResponse {
                status_code: 200,
                etag: Some(digest),
                last_modified: None,
                body,
            })
        }
    }
}

pub(crate) fn parse_proxy_provider_tolerant(
    text: &str,
    opts: &ProviderRefreshOptions,
) -> Result<(Vec<OutboundNode>, usize, Vec<ImportWarning>), String> {
    if !opts.allow_loopback_nodes_for_test {
        let imp = import_subscription_with_options(text, opts.import)
            .map_err(|_| "malformed proxy-provider payload or zero valid nodes".to_string())?;
        return Ok((imp.nodes, imp.skipped_count, imp.structured_warnings));
    }
    let mut relaxed = opts.import;
    relaxed.reject_non_global_hosts = false;
    let imp = import_subscription_with_options(text, relaxed)
        .map_err(|_| "malformed proxy-provider payload or zero valid nodes".to_string())?;
    let (mut accepted, mut skipped, mut warnings) = (
        Vec::with_capacity(imp.nodes.len()),
        imp.skipped_count,
        imp.structured_warnings,
    );
    for (idx, mut node) in imp.nodes.into_iter().enumerate() {
        if let Err(err) = validate_and_sanitize_node_with_loopback(&mut node, true, true) {
            skipped += 1;
            let (code, reason) = classify_node_error(&err);
            let raw_name = safe_warning_node_name(code, &node.name, &node.server);
            push_import_warning(
                &mut warnings,
                ImportWarning::sanitized(code, idx, raw_name, reason),
            );
            continue;
        }
        accepted.push(node);
    }
    if accepted.is_empty() {
        return Err("proxy-provider payload contained zero valid routable nodes".to_string());
    }
    Ok((accepted, skipped, warnings))
}

pub(crate) fn maybe_persist_cache(
    cache_dir: Option<&Path>,
    rel_path: Option<&str>,
    source_type: ProviderSourceType,
    body: &[u8],
) {
    if source_type == ProviderSourceType::Http
        && let (Some(dir), Some(rel)) = (cache_dir, rel_path)
        && let Ok(target) = ensure_confined_provider_parent_dirs(dir, rel)
    {
        let _ = write_atomic_file_no_backup(&target, body);
    }
}

pub(crate) fn normalize_target(raw: &str) -> String {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("DIRECT") {
        "direct".to_string()
    } else if t.eq_ignore_ascii_case("REJECT") || t.eq_ignore_ascii_case("REJECT-DROP") {
        "reject".to_string()
    } else {
        t.to_string()
    }
}
