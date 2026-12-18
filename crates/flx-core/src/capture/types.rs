//! Core data structures for bounded waterfall capture, rewrite/mock rules, and replay sources.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::capture::privacy::{BypassReason, CAPTURE_REDACTED, redact_header_value, redact_url};

pub const DEFAULT_WATERFALL_CAPACITY: usize = 512;
pub const MAX_WATERFALL_CAPACITY: usize = 2048;
pub const DEFAULT_WATERFALL_LIST_LIMIT: usize = 50;
pub const MAX_WATERFALL_LIST_LIMIT: usize = 500;
pub const MAX_REWRITE_RULES: usize = 128;
pub const MAX_HEADERS_PER_MESSAGE: usize = 64;
pub const MAX_HEADER_NAME_LEN: usize = 128;
pub const MAX_HEADER_VALUE_LEN: usize = 4096;
pub const MAX_MOCK_BODY_BYTES: usize = 256 * 1024;
pub const MAX_CUSTOM_BYPASS_DOMAINS: usize = 256;
pub const MAX_REPLAY_BODY_BYTES: usize = 256 * 1024;

/// Convert a genuinely measured stage `Duration` into milliseconds (`>= 1 ms`),
/// ensuring fast loopback/LAN operations never report a deceptive `0 ms`.
pub fn measured_stage_ms(elapsed: Duration) -> u64 {
    let ceil_ms = elapsed.as_nanos().div_ceil(1_000_000);
    ceil_ms.clamp(1, u64::MAX as u128) as u64
}

/// HTTP header name/value pair whose `Debug` impl automatically redacts sensitive values.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderPair {
    pub name: String,
    pub value: String,
}

impl HeaderPair {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }

    /// Produce a copy guaranteed to redact sensitive headers/tokens to `[REDACTED]`.
    pub fn redacted(&self) -> Self {
        Self {
            name: self.name.clone(),
            value: redact_header_value(&self.name, &self.value),
        }
    }
}

impl fmt::Debug for HeaderPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeaderPair")
            .field("name", &self.name)
            .field("value", &redact_header_value(&self.name, &self.value))
            .finish()
    }
}

/// Redact a list of headers, returning a new vector safe for waterfall/HAR/RPC output.
pub fn redact_headers(headers: &[HeaderPair]) -> Vec<HeaderPair> {
    headers.iter().map(HeaderPair::redacted).collect()
}

/// Real measured waterfall phase timings in milliseconds.
/// Phases that did not execute MUST remain `None` (never fabricated as `0 ms`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterfallTimings {
    pub dns_ms: Option<u64>,
    pub connect_ms: Option<u64>,
    pub tls_ms: Option<u64>,
    pub ttfb_ms: Option<u64>,
    pub total_ms: Option<u64>,
}

/// Redacted, bounded waterfall entry exposed via `capture.waterfall` and exported to HAR 1.2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaterfallEntry {
    pub id: String,
    pub started_at_ms: u64,
    pub method: String,
    pub url: String,
    pub host: String,
    pub scheme: String,
    pub status: Option<u16>,
    pub dns_ms: Option<u64>,
    pub connect_ms: Option<u64>,
    pub tls_ms: Option<u64>,
    pub ttfb_ms: Option<u64>,
    pub total_ms: Option<u64>,
    pub request_bytes: u64,
    pub response_bytes: u64,
    pub bytes: u64,
    pub decrypted: bool,
    pub bypassed_reason: Option<BypassReason>,
    pub rewritten: bool,
    pub mocked: bool,
    pub matched_rule_id: Option<String>,
    pub request_headers: Vec<HeaderPair>,
    pub response_headers: Vec<HeaderPair>,
    pub response_content_type: Option<String>,
}

/// Input payload for recording a captured HTTP/HTTPS exchange into `CaptureEngine`.
#[derive(Clone)]
pub struct CaptureRecordInput {
    pub started_at_ms: u64,
    pub method: String,
    pub raw_url: String,
    pub host: String,
    pub scheme: String,
    pub status: Option<u16>,
    pub timings: WaterfallTimings,
    pub request_bytes: u64,
    pub response_bytes: u64,
    pub decrypted: bool,
    pub bypassed_reason: Option<BypassReason>,
    pub rewritten: bool,
    pub mocked: bool,
    pub matched_rule_id: Option<String>,
    pub request_headers: Vec<HeaderPair>,
    pub response_headers: Vec<HeaderPair>,
    pub request_body: Vec<u8>,
}

impl fmt::Debug for CaptureRecordInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CaptureRecordInput")
            .field("method", &self.method)
            .field("url", &redact_url(&self.raw_url))
            .field("host", &self.host)
            .field("status", &self.status)
            .field("decrypted", &self.decrypted)
            .field("bypassed_reason", &self.bypassed_reason)
            .field("request_body_len", &self.request_body.len())
            .finish()
    }
}

/// Local mock HTTP response returned directly by a matching `RewriteRule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MockResponseSpec {
    pub status: u16,
    #[serde(default)]
    pub headers: Vec<HeaderPair>,
    #[serde(default)]
    pub body: String,
}

/// Declarative HTTP rewrite and local Mock rule (non-sensitive hosts only; sensitive domains bypass).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RewriteRule {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub host: String,
    #[serde(default)]
    pub path_prefix: Option<String>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub set_request_headers: Vec<HeaderPair>,
    #[serde(default)]
    pub remove_request_headers: Vec<String>,
    #[serde(default)]
    pub set_response_headers: Vec<HeaderPair>,
    #[serde(default)]
    pub remove_response_headers: Vec<String>,
    #[serde(default)]
    pub rewrite_url: Option<String>,
    #[serde(default)]
    pub mock_response: Option<MockResponseSpec>,
}

const fn default_true() -> bool {
    true
}

/// Outcome of evaluating rewrite & mock rules on an incoming request.
#[derive(Debug, Clone)]
pub struct RewriteOutcome {
    pub applied: bool,
    pub bypassed_reason: Option<BypassReason>,
    pub matched_rule_id: Option<String>,
    pub method: String,
    pub url: String,
    pub request_headers: Vec<HeaderPair>,
    pub mock_response: Option<MockResponseSpec>,
    pub set_response_headers: Vec<HeaderPair>,
    pub remove_response_headers: Vec<String>,
}

/// Filter & pagination parameters for `capture.waterfall`.
#[derive(Debug, Clone, Default)]
pub struct WaterfallQuery {
    pub limit: usize,
    pub offset: usize,
    pub host: Option<String>,
    pub method: Option<String>,
    pub status: Option<u16>,
    pub only_rewritten: bool,
    pub only_bypassed: bool,
}

/// Paginated response returned by `CaptureEngine::query_waterfall`.
#[derive(Debug, Clone, Serialize)]
pub struct WaterfallPage {
    pub total_count: usize,
    pub returned_count: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
    pub entries: Vec<WaterfallEntry>,
}

/// Current capture, HTTPS decryption, and fail-closed privacy bypass switches.
#[derive(Debug, Clone, Serialize)]
pub struct CapturePolicySnapshot {
    pub capture_enabled: bool,
    pub https_decrypt_enabled: bool,
    pub privacy_bypass_enabled: bool,
    pub rewrite_rule_count: usize,
    pub custom_bypass_domains: Vec<String>,
}

/// Internal bounded replay metadata held inside `CaptureEngine` (never serialized directly).
#[derive(Clone)]
pub struct ReplaySource {
    pub entry_id: String,
    pub method: String,
    pub raw_url: String,
    pub host: String,
    pub request_headers: Vec<HeaderPair>,
    pub request_body: Vec<u8>,
    pub bypassed_reason: Option<BypassReason>,
}

impl fmt::Debug for ReplaySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReplaySource")
            .field("entry_id", &self.entry_id)
            .field("method", &self.method)
            .field("url", &redact_url(&self.raw_url))
            .field("host", &self.host)
            .field("request_headers", &CAPTURE_REDACTED)
            .field("request_body_len", &self.request_body.len())
            .field("bypassed_reason", &self.bypassed_reason)
            .finish()
    }
}
