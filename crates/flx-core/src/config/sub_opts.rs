//! Subscription fetch route (`fetch_via`), client User-Agent normalization, sync-error helpers,
//! and RSI #09 `0600` atomic persistence for `subscriptions.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::subscription::{
    DEFAULT_AUTO_REFRESH_SECS, SubscriptionMeta, SubscriptionUserinfo, upsert_subscription_meta,
};
use crate::config::{
    ConfigError, LoadRecoveryMeta, read_regular_file_nofollow, sanitize_control_text,
    write_atomic_restricted_file_checked,
};
use crate::safety::GuardrailError;

pub const MAX_SUB_USER_AGENT_LEN: usize = 128;
pub const MAX_SUB_SYNC_ERROR_LEN: usize = 256;

/// Network route strategy for fetching or refreshing a subscription URL.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubFetchVia {
    /// Try direct first; automatically fall back to active local proxy when blocked/timed out.
    #[default]
    Auto,
    /// Force direct connection (`--noproxy *`), bypassing system or local proxy.
    Direct,
    /// Route subscription HTTP(S) fetch strictly through the active local mixed proxy port.
    Proxy,
}

impl SubFetchVia {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Direct => "direct",
            Self::Proxy => "proxy",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, GuardrailError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "direct" => Ok(Self::Direct),
            "proxy" => Ok(Self::Proxy),
            _ => Err(GuardrailError::invalid_argument(
                "fetch_via",
                "fetch_via must be one of: auto, direct, proxy",
            )),
        }
    }
}

/// Normalize a subscription `user_agent` selector (`flx`, `clash`, `shadowrocket`, or custom).
pub fn normalize_sub_user_agent(raw: &str) -> Result<String, GuardrailError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok("flx".to_string());
    }
    if trimmed.len() > MAX_SUB_USER_AGENT_LEN || trimmed.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "user_agent",
            "user_agent must be 1..=128 printable characters",
        ));
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "flx" | "default" => Ok("flx".to_string()),
        "clash" | "clash-verge" | "mihomo" => Ok("clash".to_string()),
        "shadowrocket" | "sr" => Ok("shadowrocket".to_string()),
        _ => Ok(trimmed.to_string()),
    }
}

/// Map a stored `user_agent` token (`flx` | `clash` | `shadowrocket` | custom) to an HTTP UA header.
pub fn resolve_sub_user_agent_header(ua: &str) -> String {
    let trimmed = ua.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" | "flx" | "default" => "flx/1.0".to_string(),
        "clash" | "clash-verge" | "mihomo" => "clash-verge/v2".to_string(),
        "shadowrocket" | "sr" => "Shadowrocket/2200".to_string(),
        _ => trimmed.to_string(),
    }
}

/// Sanitize and bound a human/UI-safe `sync_error` banner string (never leaks raw URL tokens).
pub fn sanitize_sync_error(raw: Option<&str>) -> Option<String> {
    let s = raw?;
    let (clean, _) = sanitize_control_text(s);
    if clean.is_empty() {
        return None;
    }
    let redacted = flx_i18n::redact_sensitive(&clean);
    let truncated: String = redacted.chars().take(MAX_SUB_SYNC_ERROR_LEN).collect();
    Some(truncated)
}

#[derive(Debug, Serialize)]
struct PersistedSubscriptionsOut<'a> {
    version: u32,
    subscriptions: &'a [SubscriptionMeta],
}

#[derive(Debug)]
struct UntrustedSubDiskRecord {
    group: String,
    url_host: String,
    fetch_url: String,
    node_count: usize,
    upload_bytes: Option<u64>,
    download_bytes: Option<u64>,
    total_bytes: Option<u64>,
    expire_unix_secs: Option<u64>,
    last_updated_unix_secs: u64,
    auto_refresh_secs: u64,
    fetch_via: SubFetchVia,
    user_agent: String,
    sync_error: Option<String>,
}

fn parse_subs_dto(raw: &[u8]) -> Result<Vec<UntrustedSubDiskRecord>, ConfigError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    let me = |e: GuardrailError| ConfigError::ParseError(e.to_string());
    let obj = crate::JsonObj::from_value(&val, false).map_err(me)?;
    let _version = obj.req_u32("version").map_err(me)?;
    let Some(arr) = obj.get("subscriptions").and_then(Value::as_array) else {
        return Err(ConfigError::ParseError(
            "missing subscriptions array".into(),
        ));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let o = crate::JsonObj::from_value(item, false).map_err(me)?;
        out.push(UntrustedSubDiskRecord {
            group: o.req_str("group").map_err(me)?,
            url_host: o.opt_str("url_host").map_err(me)?.unwrap_or_default(),
            fetch_url: o.req_str("fetch_url").map_err(me)?,
            node_count: o.opt_u64("node_count").map_err(me)?.unwrap_or(0) as usize,
            upload_bytes: o.opt_u64("upload_bytes").map_err(me)?,
            download_bytes: o.opt_u64("download_bytes").map_err(me)?,
            total_bytes: o.opt_u64("total_bytes").map_err(me)?,
            expire_unix_secs: o.opt_u64("expire_unix_secs").map_err(me)?,
            last_updated_unix_secs: o
                .opt_u64("last_updated_unix_secs")
                .map_err(me)?
                .unwrap_or(0),
            auto_refresh_secs: o
                .opt_u64("auto_refresh_secs")
                .map_err(me)?
                .unwrap_or(DEFAULT_AUTO_REFRESH_SECS),
            fetch_via: o
                .opt_str("fetch_via")
                .map_err(me)?
                .as_deref()
                .and_then(|s| SubFetchVia::parse(s).ok())
                .unwrap_or_default(),
            user_agent: o
                .opt_str("user_agent")
                .map_err(me)?
                .unwrap_or_else(|| "flx".to_string()),
            sync_error: o.opt_str("sync_error").map_err(me)?,
        });
    }
    Ok(out)
}

fn is_valid_subscriptions_bytes(raw: &[u8]) -> bool {
    parse_subs_dto(raw).is_ok()
}

/// Atomically persist subscription metadata (`0600` + CSPRNG temp + `fsync` + `rename` + `.bak`).
pub fn save_subscriptions_atomic(
    path: &Path,
    entries: &[SubscriptionMeta],
) -> Result<(), ConfigError> {
    let body = crate::to_pretty_json_string(&PersistedSubscriptionsOut {
        version: 1,
        subscriptions: entries,
    })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_subscriptions_bytes)
}

/// Load persisted subscription metadata with RSI #09 `.bak` recovery and secondary sanitization.
pub fn load_subscriptions_with_recovery(
    path: &Path,
) -> Result<(Vec<SubscriptionMeta>, LoadRecoveryMeta), ConfigError> {
    crate::config::persistence::load_file_with_bak_recovery(
        path,
        "primary subscriptions file missing",
        Vec::new,
        parse_and_sanitize_subs_file,
    )
}

fn parse_and_sanitize_subs_file(
    path: &Path,
) -> Result<(Vec<SubscriptionMeta>, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let parsed_subs = parse_subs_dto(&raw)?;
    let mut sanitized = 0usize;
    let mut out = Vec::new();
    for rec in parsed_subs {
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
        )
        .and_then(|m| {
            m.with_fetch_options(rec.fetch_via, &rec.user_agent, rec.sync_error.as_deref())
        }) else {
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
