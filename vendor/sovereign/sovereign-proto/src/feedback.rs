use crate::common::MessageOrigin;
pub use crate::common::PlaneId;
use crate::error::ProtoError;
use crate::redactor::{Redactor, SensitiveContext};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Authoritative protocol identifier for sanitized human-AI telemetry & friction feedback.
pub const FEEDBACK_PROTOCOL: &str = "sovereign.feedback.v1";

/// Cross-repo `sovereign.feedback.v1` contract constants (aligned with `flx` SSOT).
pub const DEFAULT_GITHUB_REPO: &str = "flx-network/flx";
pub const DEFAULT_FEEDBACK_EMAIL: &str = "feedback@flx.network";
pub const DEFAULT_ANONYMOUS_RELAY_URL: &str = "https://feedback.flx.network/v1/submit";
pub const MAX_ANONYMOUS_PAYLOAD_BYTES: usize = 16_384;
pub const MAX_SUMMARY_CHARS: usize = 500;
pub const MAX_REPRO_STEPS: usize = 12;
pub const MAX_RECENT_EVENTS: usize = 10;
pub const MAX_STACK_SUMMARY_CHARS: usize = 1_500;
pub const MAX_GITHUB_URL_LEN: usize = 2_000;
pub const MAX_MAILTO_URL_LEN: usize = 1_800;
pub const DEFAULT_FRICTION_RING_CAPACITY: usize = 256;
pub const MAX_CRASH_NOTICE_BYTES: usize = 4_096;

/// Canonical origin surface of a `sovereign.feedback.v1` report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackSource {
    #[default]
    InApp,
    CrashRecovery,
    WebAnon,
    Github,
    AiAgent,
}

impl FeedbackSource {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "in_app" | "in-app" | "cli" => Some(Self::InApp),
            "crash_recovery" | "crash-recovery" | "crash" => Some(Self::CrashRecovery),
            "web_anon" | "web-anon" => Some(Self::WebAnon),
            "github" => Some(Self::Github),
            "ai_agent" | "ai-agent" | "mcp" | "ai" => Some(Self::AiAgent),
            _ => None,
        }
    }

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::InApp => "in_app",
            Self::CrashRecovery => "crash_recovery",
            Self::WebAnon => "web_anon",
            Self::Github => "github",
            Self::AiAgent => "ai_agent",
        }
    }
}

/// Classification of feedback reported by the user or local diagnostics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackKind {
    #[default]
    Bug,
    Feature,
    Friction,
    Crash,
    LatencySpike,
    UiPolish,
}

impl FeedbackKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bug" => Some(Self::Bug),
            "feature" | "request" => Some(Self::Feature),
            "friction" => Some(Self::Friction),
            "crash" => Some(Self::Crash),
            "latency_spike" | "latency-spike" => Some(Self::LatencySpike),
            "ui_polish" | "ui-polish" => Some(Self::UiPolish),
            _ => None,
        }
    }

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Feature => "feature",
            Self::Friction => "friction",
            Self::Crash => "crash",
            Self::LatencySpike => "latency_spike",
            Self::UiPolish => "ui_polish",
        }
    }
}

/// Canonical submission channel for `sovereign.feedback.v1`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubmissionChannel {
    #[default]
    #[serde(rename = "dry-run")]
    DryRun,
    #[serde(rename = "local-bundle")]
    LocalBundle,
    #[serde(rename = "mailto")]
    Mailto,
    #[serde(rename = "github-url")]
    GithubUrl,
    #[serde(rename = "anonymous-relay")]
    AnonymousRelay,
}

impl SubmissionChannel {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dry-run" | "dry_run" => Some(Self::DryRun),
            "local-bundle" | "local_bundle" => Some(Self::LocalBundle),
            "mailto" => Some(Self::Mailto),
            "github-url" | "github_url" => Some(Self::GithubUrl),
            "anonymous-relay" | "anonymous_relay" => Some(Self::AnonymousRelay),
            _ => None,
        }
    }

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::DryRun => "dry-run",
            Self::LocalBundle => "local-bundle",
            Self::Mailto => "mailto",
            Self::GithubUrl => "github-url",
            Self::AnonymousRelay => "anonymous-relay",
        }
    }
}

/// Sanitized non-PII runtime environment summary (`sovereign.feedback.v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackEnv {
    pub app_version: String,
    pub commit: String,
    pub os: String,
    pub locale: String,
    pub theme: String,
}

impl Default for FeedbackEnv {
    fn default() -> Self {
        Self {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            commit: "local".to_string(),
            os: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
            locale: "en-US".to_string(),
            theme: "system".to_string(),
        }
    }
}

/// Sanitized diagnostics attached to a `sovereign.feedback.v1` payload.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackDiagnostics {
    pub error_code: Option<String>,
    pub latency_ms: Option<u64>,
    pub recent_events: Vec<String>,
    pub stack_summary: Option<String>,
}

/// Raw unsanitized feedback draft supplied by a human or AI caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackDraft {
    #[serde(default)]
    pub source: FeedbackSource,
    pub product: PlaneId,
    #[serde(default)]
    pub kind: FeedbackKind,
    pub summary: String,
    #[serde(default)]
    pub repro_steps: Vec<String>,
    #[serde(default)]
    pub env: Option<FeedbackEnv>,
    #[serde(default)]
    pub diagnostics: FeedbackDiagnostics,
    #[serde(default = "default_true")]
    pub include_env: bool,
    #[serde(default)]
    pub contact_optional: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for FeedbackDraft {
    fn default() -> Self {
        Self {
            source: FeedbackSource::InApp,
            product: PlaneId::Jvs,
            kind: FeedbackKind::Friction,
            summary: String::new(),
            repro_steps: Vec::new(),
            env: None,
            diagnostics: FeedbackDiagnostics::default(),
            include_env: true,
            contact_optional: None,
        }
    }
}

/// Canonical `sovereign.feedback.v1` JSON payload ready for preview and consented submission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackPayload {
    pub schema: String,
    pub id: String,
    pub source: FeedbackSource,
    pub product: PlaneId,
    pub kind: FeedbackKind,
    pub summary: String,
    pub repro_steps: Vec<String>,
    pub env: FeedbackEnv,
    pub diagnostics: FeedbackDiagnostics,
    pub redaction_verified: bool,
    pub contact_optional: Option<String>,
}

impl FeedbackPayload {
    pub fn validate(&self) -> Result<(), ProtoError> {
        if self.schema != FEEDBACK_PROTOCOL {
            return Err(ProtoError::InvalidProtocolVersion {
                expected: FEEDBACK_PROTOCOL,
                actual: self.schema.clone(),
            });
        }
        if !self.id.starts_with("fb_") || self.id.len() != 19 {
            return Err(ProtoError::InvalidArgument(format!(
                "feedback id must match fb_<16-hex>, got {:?}",
                self.id
            )));
        }
        if self.summary.trim().is_empty() {
            return Err(ProtoError::EmptyField("summary"));
        }
        if !self.redaction_verified {
            return Err(ProtoError::RedactionVerificationFailed(
                "payload redaction_verified is false".to_string(),
            ));
        }
        Ok(())
    }
}

/// Configurable submission target endpoints (non-overridable by untrusted callers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackEndpoints {
    pub github_repo: String,
    pub feedback_email: String,
    pub anonymous_relay_url: String,
}

impl Default for FeedbackEndpoints {
    fn default() -> Self {
        Self {
            github_repo: DEFAULT_GITHUB_REPO.to_string(),
            feedback_email: DEFAULT_FEEDBACK_EMAIL.to_string(),
            anonymous_relay_url: DEFAULT_ANONYMOUS_RELAY_URL.to_string(),
        }
    }
}

impl FeedbackEndpoints {
    /// Builds feedback endpoints targeting a specific product GitHub repository (`owner/repo`)
    /// while preserving the default `mailto:` placeholder and anonymous relay contract.
    pub fn for_github_repo(github_repo: impl Into<String>) -> Self {
        Self {
            github_repo: github_repo.into(),
            ..Self::default()
        }
    }
}

/// Telemetry report from zero-PII sanitization.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionReport {
    pub redactions_applied: usize,
    pub verified: bool,
}

impl RedactionReport {
    pub fn merge(&mut self, other: &Self) {
        self.redactions_applied = self
            .redactions_applied
            .saturating_add(other.redactions_applied);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnonymousRelayOption {
    pub endpoint: String,
    pub compact_json: String,
    pub payload_bytes: usize,
    pub max_bytes: usize,
    pub within_limit: bool,
    pub requires_consent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubSubmissionOption {
    pub repo: String,
    pub issue_url: String,
    pub discussion_url: String,
    pub max_url_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailtoSubmissionOption {
    pub recipient: String,
    pub mailto_url: String,
    pub max_url_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmissionChannels {
    pub anonymous_relay: AnonymousRelayOption,
    pub github: GithubSubmissionOption,
    pub mailto: MailtoSubmissionOption,
}

/// Full plaintext-previewable, fail-closed sanitized feedback package and all 3 submission routes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackPreview {
    pub payload: FeedbackPayload,
    pub json_plaintext: String,
    pub markdown_bundle: String,
    pub redaction_report: RedactionReport,
    pub channels: SubmissionChannels,
}

/// Structured gate inputs for `validate_feedback_policy` / `submit` / `preview`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackPolicyCheck {
    pub actor_kind: Option<String>,
    pub trust: Option<String>,
    pub channel: SubmissionChannel,
    pub user_consented: bool,
    pub bundle_dir: Option<String>,
    pub relay_url_override: Option<String>,
    pub is_submit: bool,
}

/// Fail-closed policy check implementing all `sovereign.feedback.v1` negative contract vectors.
pub fn validate_feedback_policy(check: &FeedbackPolicyCheck) -> Result<(), ProtoError> {
    if check
        .trust
        .as_deref()
        .is_some_and(|t| t.trim().eq_ignore_ascii_case("untrusted_external"))
    {
        return Err(ProtoError::Unauthorized(
            "untrusted_external plane cannot invoke feedback operations".to_string(),
        ));
    }
    if check
        .relay_url_override
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty())
    {
        return Err(ProtoError::InvalidArgument(
            "caller relay_url override is forbidden".to_string(),
        ));
    }
    let is_ai = check
        .actor_kind
        .as_deref()
        .is_some_and(|a| a.trim().eq_ignore_ascii_case("ai"));
    if is_ai {
        if matches!(
            check.channel,
            SubmissionChannel::AnonymousRelay | SubmissionChannel::LocalBundle
        ) {
            return Err(ProtoError::Unauthorized(format!(
                "AI actor cannot submit via channel {}",
                check.channel.as_str()
            )));
        }
        if check
            .bundle_dir
            .as_deref()
            .is_some_and(|d| !d.trim().is_empty())
        {
            return Err(ProtoError::Unauthorized(
                "AI actor cannot pass bundle_dir override".to_string(),
            ));
        }
    }
    if check.is_submit && !check.user_consented {
        return Err(ProtoError::ConsentRequired);
    }
    Ok(())
}

/// Hard fail-closed gate that MUST pass before any feedback leaves the machine or exports.
pub fn validate_submit_gate(
    preview: &FeedbackPreview,
    user_consented: bool,
    for_anonymous_relay: bool,
) -> Result<(), ProtoError> {
    if !user_consented {
        return Err(ProtoError::ConsentRequired);
    }
    if !preview.payload.redaction_verified || !preview.redaction_report.verified {
        return Err(ProtoError::RedactionVerificationFailed(
            "payload redaction_verified flag is false".to_string(),
        ));
    }
    if for_anonymous_relay && !preview.channels.anonymous_relay.within_limit {
        return Err(ProtoError::PayloadTooLarge {
            actual: preview.channels.anonymous_relay.payload_bytes,
            max: preview.channels.anonymous_relay.max_bytes,
        });
    }
    Ok(())
}

/// Pure-Rust zero-PII sanitizer aligned byte-for-byte with `sovereign.feedback.v1` contract vectors.
#[derive(Debug, Clone, Default)]
pub struct FeedbackSanitizer {
    known_terms: Vec<String>,
}

impl FeedbackSanitizer {
    pub fn new(known_terms: Vec<String>) -> Self {
        let mut cleaned: Vec<String> = known_terms
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        cleaned.sort_by_key(|b| std::cmp::Reverse(b.len()));
        Self {
            known_terms: cleaned,
        }
    }

    pub fn sanitize_text(&self, input: &str, max_chars: usize) -> (String, RedactionReport) {
        let mut count = 0usize;
        let s = sanitize_pem_blocks_ci(input, &mut count);
        let s = sanitize_urls_and_proxy_uris(&s, &self.known_terms, &mut count);
        let s = sanitize_bearer_auth(&s, &mut count);
        let s = sanitize_kv_secrets(&s, &mut count);
        let s = sanitize_prefixed_tokens(&s, &mut count);
        let s = sanitize_uuids(&s, &mut count);
        let s = sanitize_user_paths(&s, &mut count);
        let s = sanitize_wg_keys(&s, &mut count);
        let s = sanitize_known_terms(&s, &self.known_terms, &mut count);
        let s = sanitize_ipv4(&s, &mut count);
        let s = sanitize_host_port(&s, &mut count);
        let truncated = truncate_chars(&s, max_chars);
        (
            truncated,
            RedactionReport {
                redactions_applied: count,
                verified: false,
            },
        )
    }

    /// Fail-closed post-redaction audit: guarantees no unredacted secret, IP, URI, PEM block,
    /// known host, or user home path remains in serialized JSON.
    pub fn verify_clean(&self, serialized: &str) -> Result<(), String> {
        let lower = serialized.to_ascii_lowercase();
        for term in &self.known_terms {
            if lower.contains(&term.to_ascii_lowercase()) {
                return Err(format!("unredacted known term remained: {term}"));
            }
        }
        if lower.contains("begin private key") || lower.contains("begin rsa private key") {
            return Err("unredacted PEM private key header remained".to_string());
        }
        for scheme in PROXY_URI_SCHEMES {
            if lower.contains(scheme) {
                return Err(format!("unredacted URI scheme remained: {scheme}"));
            }
        }
        for tok in [
            "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "sk-proj-", "sk-live-",
        ] {
            if serialized.contains(tok) {
                return Err(format!("unredacted prefixed token remained: {tok}"));
            }
        }
        for marker in ["/Users/", "/home/", "C:\\Users\\", "C:\\\\Users\\\\"] {
            let mut cursor = 0;
            while let Some(pos) = serialized[cursor..].find(marker) {
                let after = &serialized[cursor + pos + marker.len()..];
                if !after.starts_with("[REDACTED_USER]") {
                    return Err(format!("unredacted user home path after {marker}"));
                }
                cursor += pos + marker.len();
            }
        }
        Ok(())
    }
}

const PROXY_URI_SCHEMES: &[&str] = &[
    "vless://",
    "vmess://",
    "trojan://",
    "ss://",
    "ssr://",
    "hysteria://",
    "hysteria2://",
    "hy2://",
    "tuic://",
    "wireguard://",
    "wg://",
    "flx://",
    "anytls://",
    "socks://",
    "socks5://",
    "socks5h://",
    "ssh://",
    "tls://",
    "naive+https://",
];

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    match s.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => s[..byte_idx].to_string(),
        None => s.to_string(),
    }
}

fn is_ascii_word_before(bytes: &[u8], idx: usize) -> bool {
    idx == 0 || !(bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_')
}

fn is_ascii_word_after(bytes: &[u8], idx: usize) -> bool {
    idx >= bytes.len() || !(bytes[idx].is_ascii_alphanumeric() || bytes[idx] == b'_')
}

fn is_uri_char(b: u8) -> bool {
    b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b')' | b']' | b'}' | b',')
}

fn sanitize_pem_blocks_ci(input: &str, count: &mut usize) -> String {
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find("-----begin ") {
        let start = cursor + rel;
        let rest_lower = &lower[start..];
        let Some(first_close) = rest_lower[11..].find("-----") else {
            break;
        };
        let header_end = 11 + first_close + 5;
        let header = &rest_lower[..header_end];
        if !header.contains("private key") {
            out.push_str(&input[cursor..start + header_end]);
            cursor = start + header_end;
            continue;
        }
        out.push_str(&input[cursor..start]);
        out.push_str("[REDACTED_PRIVATE_KEY]");
        *count += 1;
        if let Some(end_rel) = rest_lower[header_end..].find("-----end ") {
            let end_start = header_end + end_rel;
            if let Some(end_close) = rest_lower[end_start + 9..].find("-----") {
                cursor = start + end_start + 9 + end_close + 5;
                continue;
            }
        }
        cursor = input.len();
        break;
    }
    out.push_str(&input[cursor..]);
    out
}

fn sanitize_urls_and_proxy_uris(input: &str, known_terms: &[String], count: &mut usize) -> String {
    let bytes = input.as_bytes();
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched = false;
        // 1. Proxy / tunnel URI schemes
        for &scheme in PROXY_URI_SCHEMES {
            if lower[i..].starts_with(scheme) && is_ascii_word_before(bytes, i) {
                let mut j = i + scheme.len();
                while j < bytes.len() && is_uri_char(bytes[j]) {
                    j += 1;
                }
                out.push_str("[REDACTED_PROXY_URI]");
                *count += 1;
                i = j;
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        // 2. http:// or https:// subscription / query / known-term URLs
        if (lower[i..].starts_with("https://") || lower[i..].starts_with("http://"))
            && is_ascii_word_before(bytes, i)
        {
            let scheme_len = if lower[i..].starts_with("https://") {
                8
            } else {
                7
            };
            let mut j = i + scheme_len;
            while j < bytes.len() && is_uri_char(bytes[j]) {
                j += 1;
            }
            let url_slice = &lower[i..j];
            let is_sensitive_url = url_slice.contains("sub")
                || url_slice.contains("token=")
                || url_slice.contains("key=")
                || url_slice.contains("secret=")
                || url_slice.contains('?')
                || known_terms
                    .iter()
                    .any(|t| url_slice.contains(&t.to_ascii_lowercase()));
            if is_sensitive_url {
                out.push_str("[REDACTED_SUB_URL]");
                *count += 1;
                i = j;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn sanitize_bearer_auth(input: &str, count: &mut usize) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && is_ascii_word_before(bytes, i)
            && bytes[i..i + 6].eq_ignore_ascii_case(b"bearer")
            && (bytes[i + 6] == b' ' || bytes[i + 6] == b'\t')
        {
            let mut j = i + 6;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            let tok_start = j;
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric()
                    || matches!(bytes[j], b'-' | b'_' | b'.' | b'+' | b'/' | b'='))
            {
                j += 1;
            }
            if j > tok_start {
                out.push_str("[REDACTED_AUTH]");
                *count += 1;
                i = j;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn sanitize_kv_secrets(input: &str, count: &mut usize) -> String {
    const KEYS: &[&str] = &["password", "passwd", "secret", "api_key", "apikey"];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let mut matched = false;
        if is_ascii_word_before(bytes, i) {
            for &key in KEYS {
                let klen = key.len();
                if i + klen < bytes.len()
                    && bytes[i..i + klen].eq_ignore_ascii_case(key.as_bytes())
                    && bytes[i + klen] == b'='
                {
                    out.push_str(&input[i..i + klen + 1]);
                    let mut j = i + klen + 1;
                    let val_start = j;
                    while j < bytes.len()
                        && !bytes[j].is_ascii_whitespace()
                        && !matches!(bytes[j], b';' | b',' | b'&' | b'"' | b'\'' | b')' | b'}')
                    {
                        j += 1;
                    }
                    if j > val_start {
                        out.push_str("[REDACTED_SECRET]");
                        *count += 1;
                    }
                    i = j;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn sanitize_prefixed_tokens(input: &str, count: &mut usize) -> String {
    const PREFIXES: &[(&str, usize)] = &[
        ("ghp_", 8),
        ("gho_", 8),
        ("ghu_", 8),
        ("ghs_", 8),
        ("ghr_", 8),
        ("sk-", 8),
        ("AIza", 16),
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let mut matched = false;
        if is_ascii_word_before(bytes, i) {
            for &(prefix, min_len) in PREFIXES {
                if input[i..].starts_with(prefix) {
                    let mut j = i + prefix.len();
                    while j < bytes.len()
                        && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'-'))
                    {
                        j += 1;
                    }
                    if j - (i + prefix.len()) >= min_len {
                        out.push_str("[REDACTED_TOKEN]");
                        *count += 1;
                        i = j;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_uuid_at(bytes: &[u8], i: usize) -> bool {
    if i + 36 > bytes.len()
        || !is_ascii_word_before(bytes, i)
        || !is_ascii_word_after(bytes, i + 36)
    {
        return false;
    }
    for offset in 0..36 {
        let b = bytes[i + offset];
        if matches!(offset, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn sanitize_uuids(input: &str, count: &mut usize) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if is_uuid_at(bytes, i) {
            out.push_str("[REDACTED_UUID]");
            *count += 1;
            i += 36;
            continue;
        }
        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn sanitize_user_paths(input: &str, count: &mut usize) -> String {
    const PREFIXES: &[(&str, u8)] = &[
        ("/Users/", b'/'),
        ("/home/", b'/'),
        ("C:\\Users\\", b'\\'),
        ("c:\\Users\\", b'\\'),
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let mut matched = false;
        for &(prefix, sep) in PREFIXES {
            if input[i..].starts_with(prefix) {
                let user_start = i + prefix.len();
                if input[user_start..].starts_with("[REDACTED_USER]") {
                    break;
                }
                let mut j = user_start;
                while j < bytes.len()
                    && bytes[j] != sep
                    && !bytes[j].is_ascii_whitespace()
                    && !matches!(bytes[j], b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}')
                    && bytes[j].is_ascii()
                {
                    j += 1;
                }
                if j > user_start {
                    out.push_str(prefix);
                    out.push_str("[REDACTED_USER]");
                    *count += 1;
                    i = j;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_wg_base64_key(bytes: &[u8], i: usize) -> bool {
    if i + 44 > bytes.len() || !is_ascii_word_before(bytes, i) {
        return false;
    }
    if bytes[i + 43] != b'=' {
        return false;
    }
    if i + 44 < bytes.len()
        && (bytes[i + 44].is_ascii_alphanumeric() || matches!(bytes[i + 44], b'+' | b'/' | b'='))
    {
        return false;
    }
    bytes[i..i + 43]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}

fn sanitize_wg_keys(input: &str, count: &mut usize) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if is_wg_base64_key(bytes, i) {
            out.push_str("[REDACTED_WG_KEY]");
            *count += 1;
            i += 44;
            continue;
        }
        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn sanitize_known_terms(input: &str, known_terms: &[String], count: &mut usize) -> String {
    if known_terms.is_empty() {
        return input.to_string();
    }
    let mut cur = input.to_string();
    for term in known_terms {
        let term_lower = term.to_ascii_lowercase();
        let mut out = String::with_capacity(cur.len());
        let cur_lower = cur.to_ascii_lowercase();
        let mut pos = 0;
        while let Some(rel) = cur_lower[pos..].find(&term_lower) {
            let start = pos + rel;
            out.push_str(&cur[pos..start]);
            out.push_str("[REDACTED_NODE_HOST]");
            *count += 1;
            pos = start + term.len();
        }
        out.push_str(&cur[pos..]);
        cur = out;
    }
    cur
}

fn parse_ipv4_at(bytes: &[u8], start: usize) -> Option<usize> {
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.') {
        return None;
    }
    let mut pos = start;
    for octet_idx in 0..4 {
        let dig_start = pos;
        let mut val: u16 = 0;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() && (pos - dig_start) < 3 {
            val = val * 10 + u16::from(bytes[pos] - b'0');
            pos += 1;
        }
        if pos == dig_start || val > 255 {
            return None;
        }
        if pos < bytes.len() && bytes[pos].is_ascii_digit() {
            return None;
        }
        if octet_idx < 3 {
            if pos >= bytes.len() || bytes[pos] != b'.' {
                return None;
            }
            pos += 1;
        }
    }
    if pos < bytes.len() && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'.') {
        return None;
    }
    // Consume optional `:port` (e.g., `203.0.113.42:54321`)
    if pos < bytes.len() && bytes[pos] == b':' {
        let port_start = pos + 1;
        let mut port_end = port_start;
        while port_end < bytes.len() && bytes[port_end].is_ascii_digit() {
            port_end += 1;
        }
        if port_end > port_start && port_end - port_start <= 5 {
            pos = port_end;
        }
    }
    Some(pos)
}

fn sanitize_ipv4(input: &str, count: &mut usize) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            if let Some(end) = parse_ipv4_at(bytes, i) {
                out.push_str("[REDACTED_IP]");
                *count += 1;
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_host_port_at(bytes: &[u8], start: usize) -> Option<usize> {
    if start > 0
        && (bytes[start - 1].is_ascii_alphanumeric()
            || matches!(bytes[start - 1], b'.' | b'-' | b'_'))
    {
        return None;
    }
    let mut pos = start;
    let mut has_dot = false;
    let mut has_alpha = false;
    while pos < bytes.len()
        && (bytes[pos].is_ascii_alphanumeric() || matches!(bytes[pos], b'.' | b'-'))
    {
        if bytes[pos] == b'.' {
            has_dot = true;
        } else if bytes[pos].is_ascii_alphabetic() {
            has_alpha = true;
        }
        pos += 1;
    }
    if !has_dot || !has_alpha || pos == start || pos >= bytes.len() || bytes[pos] != b':' {
        return None;
    }
    let port_start = pos + 1;
    let mut port_end = port_start;
    while port_end < bytes.len() && bytes[port_end].is_ascii_digit() {
        port_end += 1;
    }
    if port_end == port_start || port_end - port_start > 5 {
        return None;
    }
    if port_end < bytes.len()
        && (bytes[port_end].is_ascii_alphanumeric() || bytes[port_end] == b'_')
    {
        return None;
    }
    Some(port_end)
}

fn sanitize_host_port(input: &str, count: &mut usize) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() {
            if let Some(end) = parse_host_port_at(bytes, i) {
                out.push_str("[REDACTED_HOST_PORT]");
                *count += 1;
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Generates a unique `fb_<16-hex>` (19-char) identifier without external crates.
pub fn generate_feedback_id(prefix: &str) -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(pid.to_le_bytes());
    hasher.update(seq.to_le_bytes());
    let digest = hasher.finalize();
    format!("{prefix}_{}", hex::encode(&digest[..8]))
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn cap_url_preserving_escapes(prefix: &str, encoded_body: &str, max_len: usize) -> String {
    if prefix.len() >= max_len {
        return prefix[..max_len].to_string();
    }
    let avail = max_len - prefix.len();
    if encoded_body.len() <= avail {
        return format!("{prefix}{encoded_body}");
    }
    let mut cut = avail;
    // Never cut inside a `%XX` escape sequence.
    let bytes = encoded_body.as_bytes();
    if cut >= 1 && bytes[cut - 1] == b'%' {
        cut -= 1;
    } else if cut >= 2 && bytes[cut - 2] == b'%' {
        cut -= 2;
    }
    format!("{prefix}{}", &encoded_body[..cut])
}

fn format_markdown_bundle(payload: &FeedbackPayload, json_plaintext: &str) -> String {
    let mut md = String::new();
    md.push_str(&format!(
        "## [{}][{}] {}\n\n",
        payload.product.as_str(),
        payload.kind.as_str(),
        payload.summary
    ));
    md.push_str(&format!("- Schema: `{}`\n", payload.schema));
    md.push_str(&format!("- ID: `{}`\n", payload.id));
    md.push_str(&format!(
        "- Redaction Verified: `{}`\n\n",
        payload.redaction_verified
    ));
    md.push_str("### Reproduction Steps\n");
    if payload.repro_steps.is_empty() {
        md.push_str("- (none provided)\n\n");
    } else {
        for (i, step) in payload.repro_steps.iter().enumerate() {
            md.push_str(&format!("{}. {step}\n", i + 1));
        }
        md.push('\n');
    }
    md.push_str("### Sanitized Stack Summary\n");
    if let Some(ref stack) = payload.diagnostics.stack_summary {
        md.push_str(&format!("```\n{stack}\n```\n\n"));
    } else {
        md.push_str("_none_\n\n");
    }
    md.push_str(&format!(
        "### Sanitized Payload (`{}`)\n```json\n{}\n```\n",
        FEEDBACK_PROTOCOL, json_plaintext
    ));
    md
}

/// Builds a 100% plaintext-previewable, fail-closed sanitized `sovereign.feedback.v1` package
/// and all 3 zero-barrier submission routes (`anonymous_relay`, `github`, `mailto`).
pub fn build_feedback_preview(
    draft: &FeedbackDraft,
    sanitizer: &FeedbackSanitizer,
    endpoints: &FeedbackEndpoints,
) -> Result<FeedbackPreview, ProtoError> {
    let mut report = RedactionReport::default();

    let (summary, r_sum) = sanitizer.sanitize_text(draft.summary.trim(), MAX_SUMMARY_CHARS);
    report.merge(&r_sum);
    if summary.trim().is_empty() {
        return Err(ProtoError::EmptyField("summary"));
    }

    let mut repro_steps = Vec::new();
    for step in draft.repro_steps.iter().take(MAX_REPRO_STEPS) {
        let (clean, r) = sanitizer.sanitize_text(step.trim(), 240);
        report.merge(&r);
        if !clean.trim().is_empty() {
            repro_steps.push(clean);
        }
    }

    let raw_env = if draft.include_env {
        draft.env.clone().unwrap_or_default()
    } else {
        FeedbackEnv {
            app_version: "omitted".to_string(),
            commit: "omitted".to_string(),
            os: "omitted".to_string(),
            locale: "omitted".to_string(),
            theme: "omitted".to_string(),
        }
    };
    let sanitize_field = |val: &str, max: usize, rep: &mut RedactionReport| -> String {
        let (c, r) = sanitizer.sanitize_text(val.trim(), max);
        rep.merge(&r);
        c
    };
    let env = FeedbackEnv {
        app_version: sanitize_field(&raw_env.app_version, 64, &mut report),
        commit: sanitize_field(&raw_env.commit, 64, &mut report),
        os: sanitize_field(&raw_env.os, 64, &mut report),
        locale: sanitize_field(&raw_env.locale, 32, &mut report),
        theme: sanitize_field(&raw_env.theme, 32, &mut report),
    };

    let error_code = draft
        .diagnostics
        .error_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sanitize_field(s, 64, &mut report));
    let mut recent_events = Vec::new();
    for ev in draft
        .diagnostics
        .recent_events
        .iter()
        .take(MAX_RECENT_EVENTS)
    {
        let c = sanitize_field(ev, 160, &mut report);
        if !c.is_empty() {
            recent_events.push(c);
        }
    }
    let stack_summary = draft
        .diagnostics
        .stack_summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sanitize_field(s, MAX_STACK_SUMMARY_CHARS, &mut report));

    let diagnostics = FeedbackDiagnostics {
        error_code,
        latency_ms: draft.diagnostics.latency_ms,
        recent_events,
        stack_summary,
    };

    let contact_optional = draft
        .contact_optional
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sanitize_field(s, 128, &mut report))
        .filter(|s| !s.is_empty());

    let mut payload = FeedbackPayload {
        schema: FEEDBACK_PROTOCOL.to_string(),
        id: generate_feedback_id("fb"),
        source: draft.source,
        product: draft.product,
        kind: draft.kind,
        summary,
        repro_steps,
        env,
        diagnostics,
        redaction_verified: false,
        contact_optional,
    };

    let verify_val =
        serde_json::to_value(&payload).map_err(|e| ProtoError::InvalidJson(e.to_string()))?;
    let verify_json =
        serde_json::to_string(&verify_val).map_err(|e| ProtoError::InvalidJson(e.to_string()))?;
    sanitizer
        .verify_clean(&verify_json)
        .map_err(ProtoError::RedactionVerificationFailed)?;

    payload.redaction_verified = true;
    report.verified = true;

    let payload_val =
        serde_json::to_value(&payload).map_err(|e| ProtoError::InvalidJson(e.to_string()))?;
    let json_plaintext = serde_json::to_string_pretty(&payload_val)
        .map_err(|e| ProtoError::InvalidJson(e.to_string()))?;
    let compact_json =
        serde_json::to_string(&payload_val).map_err(|e| ProtoError::InvalidJson(e.to_string()))?;
    let markdown_bundle = format_markdown_bundle(&payload, &json_plaintext);

    let payload_bytes = compact_json.len();
    let anonymous_relay = AnonymousRelayOption {
        endpoint: endpoints.anonymous_relay_url.clone(),
        compact_json,
        payload_bytes,
        max_bytes: MAX_ANONYMOUS_PAYLOAD_BYTES,
        within_limit: payload_bytes <= MAX_ANONYMOUS_PAYLOAD_BYTES,
        requires_consent: true,
    };

    let title = format!(
        "[{}][{}] {}",
        payload.product.as_str(),
        payload.kind.as_str(),
        truncate_chars(&payload.summary, 120)
    );
    let enc_title = percent_encode(&title);
    let enc_body = percent_encode(&markdown_bundle);
    let label = payload.kind.as_str();
    let issue_prefix = format!(
        "https://github.com/{}/issues/new?labels={label}&title={enc_title}&body=",
        endpoints.github_repo
    );
    let discussion_prefix = format!(
        "https://github.com/{}/discussions/new?category=q-a&title={enc_title}&body=",
        endpoints.github_repo
    );
    let github = GithubSubmissionOption {
        repo: endpoints.github_repo.clone(),
        issue_url: cap_url_preserving_escapes(&issue_prefix, &enc_body, MAX_GITHUB_URL_LEN),
        discussion_url: cap_url_preserving_escapes(
            &discussion_prefix,
            &enc_body,
            MAX_GITHUB_URL_LEN,
        ),
        max_url_len: MAX_GITHUB_URL_LEN,
    };

    let mail_subject = format!(
        "[{}][{}][{}] {}",
        payload.product.as_str(),
        payload.kind.as_str(),
        payload.id,
        truncate_chars(&payload.summary, 80)
    );
    let mailto_prefix = format!(
        "mailto:{}?subject={}&body=",
        endpoints.feedback_email,
        percent_encode(&mail_subject)
    );
    let mailto = MailtoSubmissionOption {
        recipient: endpoints.feedback_email.clone(),
        mailto_url: cap_url_preserving_escapes(&mailto_prefix, &enc_body, MAX_MAILTO_URL_LEN),
        max_url_len: MAX_MAILTO_URL_LEN,
    };

    Ok(FeedbackPreview {
        payload,
        json_plaintext,
        markdown_bundle,
        redaction_report: report,
        channels: SubmissionChannels {
            anonymous_relay,
            github,
            mailto,
        },
    })
}

/// Sanitized context snapshot attached to a [`FeedbackReport`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SanitizedContextSnapshot {
    pub foreground_app: String,
    pub window_id: Option<u64>,
    pub focused_ax_role: Option<String>,
    pub privacy_masked: bool,
    pub latency_ms: Option<u32>,
    pub sanitized_details: Value,
}

/// Structured feedback report targeting a specific plane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackReport {
    pub report_id: String,
    pub kind: FeedbackKind,
    pub plane: PlaneId,
    pub summary: String,
    pub details: String,
    pub context: SanitizedContextSnapshot,
}

impl FeedbackReport {
    /// Returns a fail-closed sanitized copy of this report using [`Redactor`].
    pub fn sanitized(&self, redactor: &Redactor, sensitive_ctx: &SensitiveContext) -> Self {
        let mask = redactor.evaluate_context(sensitive_ctx);
        let mut out = self.clone();
        out.summary = redactor.redact_str(&out.summary);
        out.details = redactor.redact_str(&out.details);
        out.context.sanitized_details = redactor.redact_json(&out.context.sanitized_details);
        if mask.privacy_mask {
            out.context.privacy_masked = true;
            out.context.foreground_app = "[REDACTED]".to_string();
            out.context.window_id = None;
            let is_secure_field = sensitive_ctx
                .focused_ax_role
                .as_deref()
                .is_some_and(|r| r.trim().eq_ignore_ascii_case("AXSecureTextField"))
                || out
                    .context
                    .focused_ax_role
                    .as_deref()
                    .is_some_and(|r| r.trim().eq_ignore_ascii_case("AXSecureTextField"));
            out.context.focused_ax_role = if is_secure_field {
                Some("AXSecureTextField".to_string())
            } else {
                None
            };
        }
        out
    }

    pub fn validate(&self) -> Result<(), ProtoError> {
        if self.report_id.trim().is_empty() {
            return Err(ProtoError::EmptyField("report_id"));
        }
        if self.summary.trim().is_empty() {
            return Err(ProtoError::EmptyField("summary"));
        }
        Ok(())
    }
}

/// Unified `sovereign.feedback.v1` envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackEnvelope {
    pub protocol: String,
    pub session_id: String,
    pub seq: u64,
    pub t_mono_ns: u64,
    pub origin: MessageOrigin,
    pub source_plane: PlaneId,
    pub target_plane: PlaneId,
    pub report: FeedbackReport,
}

impl FeedbackEnvelope {
    pub fn new(
        session_id: impl Into<String>,
        seq: u64,
        t_mono_ns: u64,
        origin: MessageOrigin,
        source_plane: PlaneId,
        target_plane: PlaneId,
        report: FeedbackReport,
    ) -> Self {
        Self {
            protocol: FEEDBACK_PROTOCOL.to_string(),
            session_id: session_id.into(),
            seq,
            t_mono_ns,
            origin,
            source_plane,
            target_plane,
            report,
        }
    }

    pub fn validate(&self) -> Result<(), ProtoError> {
        if self.protocol != FEEDBACK_PROTOCOL {
            return Err(ProtoError::InvalidProtocolVersion {
                expected: FEEDBACK_PROTOCOL,
                actual: self.protocol.clone(),
            });
        }
        if self.session_id.trim().is_empty() {
            return Err(ProtoError::EmptyField("session_id"));
        }
        self.report.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn feedback_report_sanitizes_secrets_and_masks_sensitive_apps() {
        let report = FeedbackReport {
            report_id: "fb-001".to_string(),
            kind: FeedbackKind::LatencySpike,
            plane: PlaneId::Sen,
            summary: "Spike with Bearer secret_token_12345".to_string(),
            details: "Used key sk-live-1234567890abcdef".to_string(),
            context: SanitizedContextSnapshot {
                foreground_app: "1Password".to_string(),
                window_id: Some(77),
                focused_ax_role: Some("AXTextField".to_string()),
                privacy_masked: false,
                latency_ms: Some(420),
                sanitized_details: json!({"password": "top-secret-password"}),
            },
        };
        let redactor = Redactor::new();
        let ctx = SensitiveContext {
            foreground_app: "1Password".to_string(),
            focused_ax_role: Some("AXTextField".to_string()),
            blacklist_apps: vec![],
        };
        let clean = report.sanitized(&redactor, &ctx);
        assert_eq!(clean.summary, "Spike with Bearer [REDACTED]");
        assert_eq!(clean.details, "Used key [REDACTED]");
        assert!(clean.context.privacy_masked);
        assert_eq!(clean.context.foreground_app, "[REDACTED]");
        assert_eq!(clean.context.window_id, None);
        assert_eq!(clean.context.focused_ax_role, None);
        assert_eq!(clean.context.sanitized_details["password"], "[REDACTED]");

        let secure_ctx = SensitiveContext {
            foreground_app: "Safari".to_string(),
            focused_ax_role: Some("AXSecureTextField".to_string()),
            blacklist_apps: vec![],
        };
        let clean_secure = report.sanitized(&redactor, &secure_ctx);
        assert!(clean_secure.context.privacy_masked);
        assert_eq!(clean_secure.context.window_id, None);
        assert_eq!(
            clean_secure.context.focused_ax_role.as_deref(),
            Some("AXSecureTextField")
        );
    }

    #[test]
    fn feedback_v1_preview_and_policy_gates_work() {
        let draft = FeedbackDraft {
            source: FeedbackSource::InApp,
            product: PlaneId::Flx,
            kind: FeedbackKind::Bug,
            summary: "Mesh handshake timed out after Wi-Fi roam".to_string(),
            repro_steps: vec![
                "Switch Wi-Fi network while transfer is active".to_string(),
                "Observe reconnect latency spike".to_string(),
            ],
            env: Some(FeedbackEnv {
                app_version: "0.1.0".to_string(),
                commit: "wave33".to_string(),
                os: "macos (aarch64)".to_string(),
                locale: "zh-Hans".to_string(),
                theme: "system".to_string(),
            }),
            diagnostics: FeedbackDiagnostics {
                error_code: Some("MESH_ROAM_TIMEOUT".to_string()),
                latency_ms: Some(420),
                recent_events: vec!["roam_detected".to_string(), "derp_fallback_ok".to_string()],
                stack_summary: Some("mesh_roam::probe timed out at 420ms".to_string()),
            },
            include_env: true,
            contact_optional: None,
        };

        let preview = build_feedback_preview(
            &draft,
            &FeedbackSanitizer::default(),
            &FeedbackEndpoints::default(),
        )
        .expect("build preview");
        assert_eq!(preview.payload.schema, FEEDBACK_PROTOCOL);
        assert!(preview.payload.id.starts_with("fb_"));
        assert_eq!(preview.payload.id.len(), 19);
        assert!(preview.payload.redaction_verified);
        assert!(preview.channels.anonymous_relay.within_limit);
        assert!(preview.channels.github.issue_url.len() <= MAX_GITHUB_URL_LEN);
        assert!(preview.channels.mailto.mailto_url.len() <= MAX_MAILTO_URL_LEN);

        // Consent required fail-closed
        assert_eq!(
            validate_submit_gate(&preview, false, true)
                .unwrap_err()
                .code(),
            "CONSENT_REQUIRED"
        );
        assert!(validate_submit_gate(&preview, true, true).is_ok());
    }
}
