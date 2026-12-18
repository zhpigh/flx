//! Wave 84A unified HTTP/HTTPS capture waterfall, fail-closed privacy bypass,
//! rule rewrite/mock engine, replay source store, and redacted HAR 1.2 exporter.

pub mod har;
pub mod privacy;
pub mod redact;
pub mod rewrite;
pub mod types;

use std::collections::VecDeque;

pub use har::{export_har_1_2, format_unix_ms_iso8601};
pub use privacy::{
    BypassReason, CAPTURE_REDACTED, check_sensitive_bypass, is_sensitive_header_name,
    is_sensitive_query_key, looks_like_secret_value, redact_header_value, redact_url,
};
pub use rewrite::{
    apply_header_mutations, evaluate_request_rewrites, validate_header_name, validate_header_pair,
    validate_rewrite_rules,
};
pub use types::{
    CapturePolicySnapshot, CaptureRecordInput, DEFAULT_WATERFALL_CAPACITY,
    DEFAULT_WATERFALL_LIST_LIMIT, HeaderPair, MAX_CUSTOM_BYPASS_DOMAINS, MAX_HEADER_NAME_LEN,
    MAX_HEADER_VALUE_LEN, MAX_HEADERS_PER_MESSAGE, MAX_MOCK_BODY_BYTES, MAX_REPLAY_BODY_BYTES,
    MAX_REWRITE_RULES, MAX_WATERFALL_CAPACITY, MAX_WATERFALL_LIST_LIMIT, MockResponseSpec,
    ReplaySource, RewriteOutcome, RewriteRule, WaterfallEntry, WaterfallPage, WaterfallQuery,
    WaterfallTimings, measured_stage_ms, redact_headers,
};

use crate::host::{contains_forbidden_host_char, extract_canonical_host};
use crate::safety::GuardrailError;

struct StoredEntry {
    entry: WaterfallEntry,
    replay: ReplaySource,
}

/// Bounded in-memory waterfall ring buffer, rewrite rule set, and fail-closed privacy bypass state.
pub struct CaptureEngine {
    capacity: usize,
    next_seq: u64,
    capture_enabled: bool,
    https_decrypt_enabled: bool,
    custom_bypass_domains: Vec<String>,
    rewrite_rules: Vec<RewriteRule>,
    entries: VecDeque<StoredEntry>,
}

impl Default for CaptureEngine {
    fn default() -> Self {
        Self::new(DEFAULT_WATERFALL_CAPACITY)
    }
}

impl std::fmt::Debug for CaptureEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureEngine")
            .field("capacity", &self.capacity)
            .field("entries", &self.entries.len())
            .field("capture_enabled", &self.capture_enabled)
            .field("https_decrypt_enabled", &self.https_decrypt_enabled)
            .field("rewrite_rules", &self.rewrite_rules.len())
            .finish()
    }
}

impl CaptureEngine {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.clamp(1, MAX_WATERFALL_CAPACITY),
            next_seq: 1,
            capture_enabled: true,
            https_decrypt_enabled: false,
            custom_bypass_domains: Vec::new(),
            rewrite_rules: Vec::new(),
            entries: VecDeque::new(),
        }
    }

    pub fn policy_snapshot(&self) -> CapturePolicySnapshot {
        CapturePolicySnapshot {
            capture_enabled: self.capture_enabled,
            https_decrypt_enabled: self.https_decrypt_enabled,
            privacy_bypass_enabled: true,
            rewrite_rule_count: self.rewrite_rules.len(),
            custom_bypass_domains: self.custom_bypass_domains.clone(),
        }
    }

    pub fn capture_enabled(&self) -> bool {
        self.capture_enabled
    }

    pub fn https_decrypt_enabled(&self) -> bool {
        self.https_decrypt_enabled
    }

    pub fn set_capture_enabled(&mut self, enabled: bool) {
        self.capture_enabled = enabled;
    }

    pub fn set_https_decrypt_enabled(&mut self, enabled: bool) {
        self.https_decrypt_enabled = enabled;
    }

    pub fn set_custom_bypass_domains(
        &mut self,
        domains: Vec<String>,
    ) -> Result<(), GuardrailError> {
        if domains.len() > MAX_CUSTOM_BYPASS_DOMAINS {
            return Err(GuardrailError::invalid_argument(
                "custom_bypass_domains",
                &format!("at most {MAX_CUSTOM_BYPASS_DOMAINS} custom bypass domains are allowed"),
            ));
        }
        let mut normalized = Vec::with_capacity(domains.len());
        for raw in domains {
            let trimmed = raw.trim();
            if trimmed.is_empty() || contains_forbidden_host_char(trimmed) {
                return Err(GuardrailError::invalid_argument(
                    "custom_bypass_domains",
                    "invalid bypass domain",
                ));
            }
            let host = extract_canonical_host(trimmed)?.to_ascii_lowercase();
            if !normalized.contains(&host) {
                normalized.push(host);
            }
        }
        self.custom_bypass_domains = normalized;
        Ok(())
    }

    pub fn set_rewrite_rules(&mut self, rules: Vec<RewriteRule>) -> Result<(), GuardrailError> {
        validate_rewrite_rules(&rules)?;
        self.rewrite_rules = rules;
        Ok(())
    }

    pub fn list_rewrite_rules(&self) -> Vec<RewriteRule> {
        self.rewrite_rules.clone()
    }

    /// Check whether a host MUST bypass decryption and rewrite (fail-closed).
    pub fn check_bypass(&self, host: &str, is_https: bool) -> Option<BypassReason> {
        if let Some(reason) = check_sensitive_bypass(host, &self.custom_bypass_domains) {
            return Some(reason);
        }
        if is_https && !self.https_decrypt_enabled {
            return Some(BypassReason::DecryptionDisabled);
        }
        None
    }

    /// Evaluate rewrite and mock rules for a request; sensitive domains ALWAYS fail-closed bypass.
    pub fn evaluate_request(
        &self,
        host: &str,
        method: &str,
        url: &str,
        headers: &[HeaderPair],
    ) -> RewriteOutcome {
        evaluate_request_rewrites(
            host,
            method,
            url,
            headers,
            &self.rewrite_rules,
            &self.custom_bypass_domains,
        )
    }

    /// Record a completed exchange into the bounded ring buffer (strictly redacting `WaterfallEntry`).
    pub fn record(&mut self, input: CaptureRecordInput) -> WaterfallEntry {
        let id = format!("cap-{}", self.next_seq);
        self.next_seq = self.next_seq.saturating_add(1);

        let bypassed = input
            .bypassed_reason
            .or_else(|| check_sensitive_bypass(&input.host, &self.custom_bypass_domains));
        let is_privacy_bypassed = bypassed.is_some_and(BypassReason::is_privacy_sensitive);

        let safe_url = redact_url(&input.raw_url);
        let safe_req_headers = if is_privacy_bypassed {
            Vec::new()
        } else {
            redact_headers(&input.request_headers)
        };
        let safe_resp_headers = if is_privacy_bypassed {
            Vec::new()
        } else {
            redact_headers(&input.response_headers)
        };
        let content_type = safe_resp_headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("content-type"))
            .map(|h| h.value.clone());

        let entry = WaterfallEntry {
            id: id.clone(),
            started_at_ms: input.started_at_ms,
            method: input.method.clone(),
            url: safe_url,
            host: input.host.clone(),
            scheme: input.scheme,
            status: input.status,
            dns_ms: input.timings.dns_ms,
            connect_ms: input.timings.connect_ms,
            tls_ms: input.timings.tls_ms,
            ttfb_ms: input.timings.ttfb_ms,
            total_ms: input.timings.total_ms,
            request_bytes: input.request_bytes,
            response_bytes: input.response_bytes,
            bytes: input.request_bytes.saturating_add(input.response_bytes),
            decrypted: input.decrypted && bypassed.is_none(),
            bypassed_reason: bypassed,
            rewritten: input.rewritten && bypassed.is_none(),
            mocked: input.mocked && bypassed.is_none(),
            matched_rule_id: if bypassed.is_none() {
                input.matched_rule_id
            } else {
                None
            },
            request_headers: safe_req_headers,
            response_headers: safe_resp_headers,
            response_content_type: content_type,
        };

        // Fail-closed: never retain raw credentials or body for bypassed sensitive domains.
        let replay = ReplaySource {
            entry_id: id,
            method: input.method,
            raw_url: if is_privacy_bypassed {
                entry.url.clone()
            } else {
                input.raw_url
            },
            host: input.host,
            request_headers: if bypassed.is_some() {
                Vec::new()
            } else {
                input.request_headers
            },
            request_body: if bypassed.is_some() {
                Vec::new()
            } else {
                let cap = input.request_body.len().min(MAX_REPLAY_BODY_BYTES);
                input.request_body[..cap].to_vec()
            },
            bypassed_reason: bypassed,
        };

        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(StoredEntry {
            entry: entry.clone(),
            replay,
        });
        entry
    }

    /// Query waterfall entries (newest-first) with filtering and pagination.
    pub fn query_waterfall(&self, q: &WaterfallQuery) -> WaterfallPage {
        let limit = if q.limit == 0 {
            DEFAULT_WATERFALL_LIST_LIMIT
        } else {
            q.limit.min(MAX_WATERFALL_LIST_LIMIT)
        };
        let host_filter = q.host.as_deref().map(str::to_ascii_lowercase);
        let method_filter = q.method.as_deref().map(str::to_ascii_uppercase);

        let filtered: Vec<&WaterfallEntry> = self
            .entries
            .iter()
            .rev()
            .map(|s| &s.entry)
            .filter(|e| {
                if let Some(ref hf) = host_filter
                    && !e.host.to_ascii_lowercase().contains(hf)
                {
                    return false;
                }
                if let Some(ref mf) = method_filter
                    && !e.method.eq_ignore_ascii_case(mf)
                {
                    return false;
                }
                if let Some(st) = q.status
                    && e.status != Some(st)
                {
                    return false;
                }
                if q.only_rewritten && !e.rewritten {
                    return false;
                }
                if q.only_bypassed && e.bypassed_reason.is_none() {
                    return false;
                }
                true
            })
            .collect();

        let total_count = filtered.len();
        let slice: Vec<WaterfallEntry> = filtered
            .into_iter()
            .skip(q.offset)
            .take(limit)
            .cloned()
            .collect();
        let returned_count = slice.len();
        let has_more = q.offset.saturating_add(returned_count) < total_count;
        WaterfallPage {
            total_count,
            returned_count,
            offset: q.offset,
            limit,
            has_more,
            entries: slice,
        }
    }

    /// Look up internal replay source by waterfall entry ID.
    pub fn get_replay_source(&self, entry_id: &str) -> Option<ReplaySource> {
        self.entries
            .iter()
            .rev()
            .find(|s| s.entry.id == entry_id)
            .map(|s| s.replay.clone())
    }

    /// Export matching entries as a strictly redacted HAR 1.2 JSON string + exported count.
    pub fn export_har(
        &self,
        limit: usize,
        host_filter: Option<&str>,
        entry_ids: Option<&[String]>,
    ) -> (String, usize) {
        let cap = if limit == 0 {
            200
        } else {
            limit.min(MAX_WATERFALL_LIST_LIMIT)
        };
        let host_lc = host_filter.map(str::to_ascii_lowercase);
        let selected: Vec<WaterfallEntry> = self
            .entries
            .iter()
            .map(|s| &s.entry)
            .filter(|e| {
                if let Some(ids) = entry_ids
                    && !ids.iter().any(|id| id == &e.id)
                {
                    return false;
                }
                if let Some(ref hf) = host_lc
                    && !e.host.to_ascii_lowercase().contains(hf)
                {
                    return false;
                }
                true
            })
            .rev()
            .take(cap)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let count = selected.len();
        (export_har_1_2(&selected), count)
    }
}

#[cfg(test)]
mod tests;
