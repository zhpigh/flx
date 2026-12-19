//! Public types for conditional provider HTTP fetch and `ProviderRefreshCache`.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Serialize, Serializer};

use crate::config::OutboundNode;
use crate::config::clash_providers::RuleProviderBehavior;
use crate::routing::RouteRule;
use crate::subscription::SubscriptionImportOptions;
use crate::subscription::guard::{MAX_SUBSCRIPTION_PAYLOAD_BYTES, has_control_char};
use crate::subscription::warnings::ImportWarning;

/// Maximum cached proxy-providers or rule-providers tracked per cache instance.
pub const MAX_CACHED_PROVIDERS: usize = 64;
/// Maximum payload bytes for a single rule-provider fetch/file read (4 MiB).
pub const MAX_PROVIDER_RULE_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
const MAX_ETAG_LEN: usize = 256;
const MIN_TIMEOUT_MS: u64 = 100;
const MAX_TIMEOUT_MS: u64 = 60_000;

/// Configuration for conditional HTTP provider fetching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderHttpFetchConfig {
    pub timeout: Duration,
    pub max_body_bytes: usize,
    /// Production default is strictly `false` (blocks loopback, private, link-local, metadata, NAT64).
    pub allow_loopback_for_test: bool,
}

impl Default for ProviderHttpFetchConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            max_body_bytes: MAX_SUBSCRIPTION_PAYLOAD_BYTES,
            allow_loopback_for_test: false,
        }
    }
}

impl ProviderHttpFetchConfig {
    pub fn sanitized(self) -> Self {
        Self {
            timeout: self.timeout.clamp(
                Duration::from_millis(MIN_TIMEOUT_MS),
                Duration::from_millis(MAX_TIMEOUT_MS),
            ),
            max_body_bytes: self
                .max_body_bytes
                .clamp(1024, MAX_PROVIDER_RULE_PAYLOAD_BYTES),
            allow_loopback_for_test: self.allow_loopback_for_test,
        }
    }

    pub fn with_loopback_allowed_for_test(mut self) -> Self {
        self.allow_loopback_for_test = true;
        self
    }
}

/// Conditional HTTP response consumed by `ProviderRefreshCache`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderHttpResponse {
    pub status_code: u16,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub body: Vec<u8>,
}

/// Sanitized provider fetch error — NEVER stores raw URLs, query parameters, or credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderFetchError {
    InvalidUrl(&'static str),
    SsrfBlocked(&'static str),
    UnsupportedScheme(&'static str),
    ConnectFailed,
    IoFailed,
    Timeout,
    BodyTooLarge { limit_bytes: usize },
    MalformedHttpResponse(&'static str),
    UnexpectedStatus(u16),
}

impl ProviderFetchError {
    pub fn safe_reason(self) -> String {
        match self {
            Self::InvalidUrl(r) => format!("invalid provider URL: {r}"),
            Self::SsrfBlocked(r) => format!("SSRF guard blocked provider endpoint: {r}"),
            Self::UnsupportedScheme(r) => format!("unsupported provider URL scheme: {r}"),
            Self::ConnectFailed => "failed to connect to provider endpoint".into(),
            Self::IoFailed => "network I/O error while reading provider response".into(),
            Self::Timeout => "provider fetch timed out".into(),
            Self::BodyTooLarge { limit_bytes } => {
                format!("provider response exceeded {limit_bytes}-byte cap")
            }
            Self::MalformedHttpResponse(r) => format!("malformed provider HTTP response: {r}"),
            Self::UnexpectedStatus(code) => format!("provider returned HTTP status {code}"),
        }
    }
}

/// Sanitize an HTTP `ETag` or `Last-Modified` header value (no control chars, bounded length).
pub fn sanitize_http_validator(raw: &str) -> Option<String> {
    let t = raw.trim();
    (!t.is_empty() && t.len() <= MAX_ETAG_LEN && !has_control_char(t)).then(|| t.to_string())
}

/// Discriminator between `proxy-providers` and `rule-providers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Proxy,
    Rule,
}

/// Outcome status of a single provider refresh attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderRefreshStatus {
    Updated,
    NotModified,
    FreshCached,
    DegradedRetained,
    Failed,
}

/// Options governing provider HTTP fetch, node validation, and optional confined disk caching.
#[derive(Debug, Clone, Default)]
pub struct ProviderRefreshOptions {
    pub http: ProviderHttpFetchConfig,
    pub import: SubscriptionImportOptions,
    /// Test-only switch allowing strict native loopback (`127.0.0.0/8`, `::1`) nodes while still
    /// rejecting private/metadata/link-local/NAT64 SSRF hosts.
    pub allow_loopback_nodes_for_test: bool,
    pub cache_dir: Option<PathBuf>,
}

/// Read-only snapshot of a cached `proxy-providers` entry (redacted nodes, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProxyProviderSnapshot {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    pub revision: u64,
    pub parse_count: u64,
    pub not_modified_hits: u64,
    pub consecutive_failures: u32,
    pub interval_secs: u64,
    #[serde(serialize_with = "serialize_redacted_nodes")]
    pub nodes: Vec<OutboundNode>,
    pub skipped_nodes: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<ImportWarning>,
}

/// Read-only snapshot of a cached `rule-providers` entry (RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleProviderSnapshot {
    pub name: String,
    pub behavior: RuleProviderBehavior,
    pub target_outbound: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    pub revision: u64,
    pub parse_count: u64,
    pub not_modified_hits: u64,
    pub consecutive_failures: u32,
    pub interval_secs: u64,
    pub rules: Vec<RouteRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<ImportWarning>,
}

/// Structured result of one provider refresh cycle (RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderRefreshOutcome {
    pub provider_name: String,
    pub kind: ProviderKind,
    pub status: ProviderRefreshStatus,
    pub revision: u64,
    pub parse_count: u64,
    pub not_modified_hits: u64,
    pub item_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<ImportWarning>,
}

fn serialize_redacted_nodes<S: Serializer>(
    nodes: &[OutboundNode],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let views: Vec<_> = nodes.iter().map(OutboundNode::to_redacted_view).collect();
    views.serialize(serializer)
}
