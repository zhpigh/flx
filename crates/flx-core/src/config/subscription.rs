//! Subscription quota/expiry (`Subscription-Userinfo`) parser and bounded per-group metadata store.
//!
//! Security invariants:
//! - RSI #06 (L-017): `SubscriptionUserinfo`, `SubscriptionMeta`, and `SubscriptionMetaView` are strictly `Serialize`-only.
//! - RSI #09: Atomic `0600` persistence via `save_subscriptions_atomic` with validated `.bak` recovery.
//! - Zero token leakage: `SubscriptionMetaView` and `Debug` NEVER expose raw URLs or query tokens.

use std::fmt;

use serde::Serialize;

use crate::config::sanitize_control_text;
pub use crate::config::sub_opts::{
    SubFetchVia, load_subscriptions_with_recovery, normalize_sub_user_agent, sanitize_sync_error,
    save_subscriptions_atomic,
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
    pub fetch_via: SubFetchVia,
    pub user_agent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sync_error: Option<String>,
}

impl fmt::Debug for SubscriptionMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubscriptionMeta")
            .field("group", &self.group)
            .field("url_host", &self.url_host)
            .field("fetch_url", &"[REDACTED]")
            .field("node_count", &self.node_count)
            .field("last_updated_unix_secs", &self.last_updated_unix_secs)
            .field("auto_refresh_secs", &self.auto_refresh_secs)
            .field("fetch_via", &self.fetch_via)
            .field("user_agent", &self.user_agent)
            .field("sync_error", &self.sync_error)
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
    pub fetch_via: SubFetchVia,
    pub user_agent: String,
    pub sync_error: Option<String>,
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
            fetch_via: SubFetchVia::Auto,
            user_agent: "flx".to_string(),
            sync_error: None,
        })
    }

    pub fn with_fetch_options(
        mut self,
        fetch_via: SubFetchVia,
        user_agent: &str,
        sync_error: Option<&str>,
    ) -> Result<Self, GuardrailError> {
        self.fetch_via = fetch_via;
        self.user_agent = normalize_sub_user_agent(user_agent)?;
        self.sync_error = sanitize_sync_error(sync_error);
        Ok(self)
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
            fetch_via: self.fetch_via,
            user_agent: self.user_agent.clone(),
            sync_error: self.sync_error.clone(),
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
    crate::compact_sort_by(entries, |a, b| a.group.cmp(&b.group));
    Ok(())
}
