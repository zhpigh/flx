//! Subscription quota/expiry (`Subscription-Userinfo`) parser and bounded per-group metadata store.
//!
//! Security invariants:
//! - RSI #06 (L-017): `SubscriptionUserinfo` and `SubscriptionMetaView` are strictly `Serialize`-only.
//! - RSI #09: Atomic `0600` persistence via `write_atomic_restricted_file_checked` with validated
//!   `.bak` dual-generation recovery and `O_NOFOLLOW` regular-file reads.
//! - Zero token leakage: `SubscriptionMetaView` and `Debug` NEVER expose raw URLs or query tokens.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{
    ConfigError, LoadRecoveryMeta, backup_path_for, is_permission_refusal, path_exists_nofollow,
    read_regular_file_nofollow, sanitize_control_text, write_atomic_restricted_file_checked,
};
use crate::host::extract_canonical_host;
use crate::safety::GuardrailError;

pub const MAX_SUBSCRIPTION_GROUPS: usize = 64;
pub const MAX_SUBSCRIPTION_URL_LEN: usize = 2048;
pub const MAX_SUBSCRIPTION_GROUP_LEN: usize = 128;
pub const MAX_USERINFO_HEADER_LEN: usize = 1024;
pub const DEFAULT_AUTO_REFRESH_SECS: u64 = 86_400;
pub const MAX_AUTO_REFRESH_SECS: u64 = 604_800;

/// Parsed `Subscription-Userinfo` HTTP header (`upload`, `download`, `total`, `expire`).
/// Strictly `Serialize`-only (RSI #06).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SubscriptionUserinfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upload_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expire_unix_secs: Option<u64>,
}

impl SubscriptionUserinfo {
    /// Parse standard `Subscription-Userinfo: upload=X; download=Y; total=Z; expire=T`.
    /// Case-insensitive, order-independent, safe `u64` overflow/malformed check; returns `None` otherwise.
    pub fn parse_header(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.len() > MAX_USERINFO_HEADER_LEN
            || trimmed.chars().any(char::is_control)
        {
            return None;
        }
        let mut out = Self::default();
        let mut matched_any = false;
        for segment in trimmed.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (raw_k, raw_v) = segment.split_once('=')?;
            let val_str = raw_v.trim();
            match raw_k.trim().to_ascii_lowercase().as_str() {
                "upload" => {
                    out.upload_bytes = Some(parse_strict_u64(val_str)?);
                    matched_any = true;
                }
                "download" => {
                    out.download_bytes = Some(parse_strict_u64(val_str)?);
                    matched_any = true;
                }
                "total" => {
                    out.total_bytes = Some(parse_strict_u64(val_str)?);
                    matched_any = true;
                }
                "expire" => {
                    out.expire_unix_secs = Some(parse_strict_u64(val_str)?);
                    matched_any = true;
                }
                _ => {}
            }
        }
        matched_any.then_some(out)
    }

    pub fn used_bytes(&self) -> Option<u64> {
        self.upload_bytes
            .unwrap_or(0)
            .checked_add(self.download_bytes.unwrap_or(0))
    }

    pub fn remaining_bytes(&self) -> Option<u64> {
        let total = self.total_bytes?;
        Some(total.saturating_sub(self.used_bytes().unwrap_or(u64::MAX)))
    }
}

fn parse_strict_u64(s: &str) -> Option<u64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse::<u64>().ok())
        .flatten()
}

/// Internal per-group subscription metadata persisted to `0600` `subscriptions.json`.
/// `Debug` redacts `fetch_url`; external callers only ever receive `SubscriptionMetaView`.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct SubscriptionMeta {
    pub group: String,
    pub url_host: String,
    fetch_url: String,
    pub node_count: usize,
    pub upload_bytes: Option<u64>,
    pub download_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub expire_unix_secs: Option<u64>,
    pub last_updated_unix_secs: u64,
    pub auto_refresh_secs: u64,
}

impl fmt::Debug for SubscriptionMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubscriptionMeta")
            .field("group", &self.group)
            .field("url_host", &self.url_host)
            .field("fetch_url", &"[REDACTED]")
            .field("node_count", &self.node_count)
            .field("upload_bytes", &self.upload_bytes)
            .field("download_bytes", &self.download_bytes)
            .field("total_bytes", &self.total_bytes)
            .field("expire_unix_secs", &self.expire_unix_secs)
            .field("last_updated_unix_secs", &self.last_updated_unix_secs)
            .field("auto_refresh_secs", &self.auto_refresh_secs)
            .finish()
    }
}

/// Redacted read-only wire view of a subscription group (`Serialize`-only, RSI #06).
/// NEVER exposes raw subscription URL, path, or query string tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubscriptionMetaView {
    pub group: String,
    pub url_host: String,
    pub node_count: usize,
    pub upload_bytes: Option<u64>,
    pub download_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub expire_unix_secs: Option<u64>,
    pub last_updated_unix_secs: u64,
    pub auto_refresh_secs: u64,
}

impl SubscriptionMeta {
    pub fn new(
        group: &str,
        fetch_url: &str,
        node_count: usize,
        userinfo: Option<SubscriptionUserinfo>,
        last_updated_unix_secs: u64,
        auto_refresh_secs: u64,
    ) -> Result<Self, GuardrailError> {
        let (clean_group, _) = sanitize_control_text(group);
        if clean_group.is_empty() || clean_group.len() > MAX_SUBSCRIPTION_GROUP_LEN {
            return Err(GuardrailError::invalid_argument(
                "group",
                "subscription group must be 1..=128 printable bytes",
            ));
        }
        let clean_url = validate_stored_subscription_url(fetch_url)?;
        let url_host = extract_canonical_host(&clean_url)?;
        Ok(Self {
            group: clean_group,
            url_host,
            fetch_url: clean_url,
            node_count,
            upload_bytes: userinfo.and_then(|u| u.upload_bytes),
            download_bytes: userinfo.and_then(|u| u.download_bytes),
            total_bytes: userinfo.and_then(|u| u.total_bytes),
            expire_unix_secs: userinfo.and_then(|u| u.expire_unix_secs),
            last_updated_unix_secs,
            auto_refresh_secs: auto_refresh_secs.min(MAX_AUTO_REFRESH_SECS),
        })
    }

    pub fn fetch_url(&self) -> &str {
        &self.fetch_url
    }

    pub fn to_view(&self) -> SubscriptionMetaView {
        SubscriptionMetaView {
            group: self.group.clone(),
            url_host: self.url_host.clone(),
            node_count: self.node_count,
            upload_bytes: self.upload_bytes,
            download_bytes: self.download_bytes,
            total_bytes: self.total_bytes,
            expire_unix_secs: self.expire_unix_secs,
            last_updated_unix_secs: self.last_updated_unix_secs,
            auto_refresh_secs: self.auto_refresh_secs,
        }
    }
}

fn validate_stored_subscription_url(raw: &str) -> Result<String, GuardrailError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_SUBSCRIPTION_URL_LEN
        || trimmed.chars().any(char::is_control)
    {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL must be 1..=2048 printable bytes",
        ));
    }
    let Some((scheme, _)) = trimmed.split_once("://") else {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription URL must include http:// or https:// scheme",
        ));
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(GuardrailError::invalid_argument(
            "url",
            "only http:// and https:// subscription URLs are permitted",
        ));
    }
    Ok(trimmed.to_string())
}

/// Upsert a `SubscriptionMeta` entry into a bounded list (`<= MAX_SUBSCRIPTION_GROUPS`).
pub fn upsert_subscription_meta(
    entries: &mut Vec<SubscriptionMeta>,
    entry: SubscriptionMeta,
) -> Result<(), GuardrailError> {
    if let Some(existing) = entries.iter_mut().find(|e| e.group == entry.group) {
        *existing = entry;
        return Ok(());
    }
    if entries.len() >= MAX_SUBSCRIPTION_GROUPS {
        return Err(GuardrailError::invalid_argument(
            "group",
            "maximum subscription group capacity (64) reached",
        ));
    }
    entries.push(entry);
    entries.sort_by(|a, b| a.group.cmp(&b.group));
    Ok(())
}

#[derive(Debug, Serialize)]
struct PersistedSubscriptionsOut<'a> {
    version: u32,
    subscriptions: &'a [SubscriptionMeta],
}

#[derive(Debug, Deserialize)]
struct UntrustedSubscriptionsFile {
    #[allow(dead_code)]
    version: u32,
    subscriptions: Vec<UntrustedSubDiskRecord>,
}

#[derive(Debug, Deserialize)]
struct UntrustedSubDiskRecord {
    group: String,
    #[serde(default)]
    url_host: String,
    fetch_url: String,
    #[serde(default)]
    node_count: usize,
    #[serde(default)]
    upload_bytes: Option<u64>,
    #[serde(default)]
    download_bytes: Option<u64>,
    #[serde(default)]
    total_bytes: Option<u64>,
    #[serde(default)]
    expire_unix_secs: Option<u64>,
    #[serde(default)]
    last_updated_unix_secs: u64,
    #[serde(default = "default_auto_refresh")]
    auto_refresh_secs: u64,
}

const fn default_auto_refresh() -> u64 {
    DEFAULT_AUTO_REFRESH_SECS
}

fn is_valid_subscriptions_bytes(raw: &[u8]) -> bool {
    serde_json::from_slice::<UntrustedSubscriptionsFile>(raw).is_ok()
}

/// Atomically persist subscription metadata (`0600` + CSPRNG temp + `fsync` + `rename` + `.bak`).
pub fn save_subscriptions_atomic(
    path: &Path,
    entries: &[SubscriptionMeta],
) -> Result<(), ConfigError> {
    let body = serde_json::to_string_pretty(&PersistedSubscriptionsOut {
        version: 1,
        subscriptions: entries,
    })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_subscriptions_bytes)
}

/// Load persisted subscription metadata with RSI #09 `.bak` recovery and secondary sanitization.
pub fn load_subscriptions_with_recovery(
    path: &Path,
) -> Result<(Vec<SubscriptionMeta>, LoadRecoveryMeta), ConfigError> {
    let bak = backup_path_for(path);
    if !path_exists_nofollow(path) {
        if path_exists_nofollow(&bak) {
            let (items, sanitized_fields) = parse_and_sanitize_subs_file(&bak)?;
            return Ok((
                items,
                LoadRecoveryMeta {
                    recovered_from_backup: true,
                    primary_error: Some("primary subscriptions file missing".to_string()),
                    sanitized_fields,
                },
            ));
        }
        return Ok((Vec::new(), LoadRecoveryMeta::default()));
    }
    match parse_and_sanitize_subs_file(path) {
        Ok((items, sanitized_fields)) => Ok((
            items,
            LoadRecoveryMeta {
                recovered_from_backup: false,
                primary_error: None,
                sanitized_fields,
            },
        )),
        Err(primary_err) => {
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
                && let Ok((items, sanitized_fields)) = parse_and_sanitize_subs_file(&bak)
            {
                return Ok((
                    items,
                    LoadRecoveryMeta {
                        recovered_from_backup: true,
                        primary_error: Some(primary_err.to_string()),
                        sanitized_fields,
                    },
                ));
            }
            Err(primary_err)
        }
    }
}

fn parse_and_sanitize_subs_file(
    path: &Path,
) -> Result<(Vec<SubscriptionMeta>, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let text = String::from_utf8(raw).map_err(|e| {
        ConfigError::ParseError(format!("invalid UTF-8 in subscriptions.json: {e}"))
    })?;
    let parsed: UntrustedSubscriptionsFile = serde_json::from_str(&text)?;
    let mut sanitized = 0usize;
    let mut out = Vec::new();
    for rec in parsed.subscriptions {
        let userinfo = SubscriptionUserinfo {
            upload_bytes: rec.upload_bytes,
            download_bytes: rec.download_bytes,
            total_bytes: rec.total_bytes,
            expire_unix_secs: rec.expire_unix_secs,
        };
        let has_any = userinfo.upload_bytes.is_some()
            || userinfo.download_bytes.is_some()
            || userinfo.total_bytes.is_some()
            || userinfo.expire_unix_secs.is_some();
        let Ok(meta) = SubscriptionMeta::new(
            &rec.group,
            &rec.fetch_url,
            rec.node_count,
            has_any.then_some(userinfo),
            rec.last_updated_unix_secs,
            rec.auto_refresh_secs,
        ) else {
            sanitized += 1;
            continue;
        };
        if meta.group != rec.group
            || meta.url_host != rec.url_host
            || meta.auto_refresh_secs != rec.auto_refresh_secs
        {
            sanitized += 1;
        }
        if upsert_subscription_meta(&mut out, meta).is_err() {
            sanitized += 1;
        }
    }
    Ok((out, sanitized))
}
