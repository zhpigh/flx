//! Input sanitization, private-Bot SSRF / allowlist guards, and zeroize-on-drop
//! redacted upstream API secret slots for `sovereign.brain.v1`.

use std::fmt;
use std::net::IpAddr;

use zeroize::Zeroize;

use crate::host::{
    contains_forbidden_host_char, extract_canonical_host, is_loopback_hostname, is_non_global_ipv6,
};
use crate::strict_json::is_valid_identifier_slug;
use crate::subscription::guard::is_globally_routable_node_ip;

use super::BrainError;

pub const MAX_BRAIN_ALLOWED_TARGETS: usize = 32;
pub const MAX_BRAIN_TARGET_LEN: usize = 256;

/// Zeroize-on-drop holder for an upstream cloud API key stored strictly on the host side.
#[derive(Clone, PartialEq, Eq)]
pub struct UpstreamSecretSlot {
    pub slot_id: String,
    pub provider: String,
    secret: String,
}

impl UpstreamSecretSlot {
    #[inline(never)]
    pub fn new(
        slot_id: impl Into<String>,
        provider: impl Into<String>,
        secret: impl Into<String>,
    ) -> Result<Self, BrainError> {
        let slot_id = slot_id.into();
        let provider = provider.into();
        let secret = secret.into();
        validate_strict_brain_slug("slot_id", &slot_id)?;
        validate_trimmed_non_empty("provider", &provider, 64)?;
        if secret.is_empty() || secret.trim() != secret || secret.chars().any(char::is_control) {
            return Err(BrainError::InvalidArgument("secret"));
        }
        Ok(Self {
            slot_id,
            provider,
            secret,
        })
    }

    pub fn expose_for_host_proxy_only(&self) -> &str {
        &self.secret
    }

    pub fn scrub(&mut self) -> bool {
        self.secret.zeroize();
        self.secret.as_bytes().iter().all(|&b| b == 0)
    }
}

impl fmt::Debug for UpstreamSecretSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UpstreamSecretSlot")
            .field("slot_id", &self.slot_id)
            .field("provider", &self.provider)
            .field("secret", &"[REDACTED]")
            .finish()
    }
}

impl Drop for UpstreamSecretSlot {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

#[inline(never)]
pub fn validate_strict_brain_slug(field: &'static str, raw: &str) -> Result<(), BrainError> {
    if raw.is_empty()
        || raw.trim() != raw
        || raw.chars().any(char::is_control)
        || !is_valid_identifier_slug(raw)
    {
        return Err(BrainError::InvalidArgument(field));
    }
    Ok(())
}

#[inline(never)]
pub fn validate_trimmed_non_empty(
    field: &'static str,
    raw: &str,
    max_len: usize,
) -> Result<(), BrainError> {
    if raw.is_empty()
        || raw.trim() != raw
        || raw.len() > max_len
        || raw.chars().any(char::is_control)
    {
        return Err(BrainError::InvalidArgument(field));
    }
    Ok(())
}

#[inline(never)]
pub fn canonicalize_public_bot_host(raw: &str) -> Result<String, BrainError> {
    if raw.is_empty() || raw.len() > MAX_BRAIN_TARGET_LEN || contains_forbidden_host_char(raw) {
        return Err(BrainError::BotTargetSsrfBlocked);
    }
    if let Some((scheme, _)) = raw.split_once("://")
        && !scheme.eq_ignore_ascii_case("https")
        && !scheme.eq_ignore_ascii_case("http")
    {
        return Err(BrainError::BotTargetSsrfBlocked);
    }
    let canonical = extract_canonical_host(raw).map_err(|_| BrainError::BotTargetSsrfBlocked)?;
    let lower = canonical.to_ascii_lowercase();

    if let Ok(ip) = lower.parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V6(v6) if is_non_global_ipv6(v6) => true,
            other => !is_globally_routable_node_ip(other),
        };
        if blocked {
            return Err(BrainError::BotTargetSsrfBlocked);
        }
        return Ok(lower);
    }
    if (!lower.contains(':') && is_obfuscated_numeric_v4(&lower))
        || lower.contains("..")
        || lower.starts_with('.')
        || is_loopback_hostname(&lower)
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower.ends_with(".lan")
        || lower.ends_with(".home.arpa")
        || lower == "metadata.google.internal"
    {
        return Err(BrainError::BotTargetSsrfBlocked);
    }
    Ok(lower)
}

#[inline(never)]
pub fn validate_allowed_targets(raw_targets: &[String]) -> Result<Vec<String>, BrainError> {
    if raw_targets.is_empty() {
        return Err(BrainError::InvalidArgument("allowed_targets"));
    }
    if raw_targets.len() > MAX_BRAIN_ALLOWED_TARGETS {
        return Err(BrainError::CapacityExceeded("allowed_targets"));
    }
    let mut out = Vec::with_capacity(raw_targets.len());
    for t in raw_targets {
        let host = canonicalize_public_bot_host(t)?;
        if !out.iter().any(|existing| existing == &host) {
            out.push(host);
        }
    }
    crate::compact_sort(&mut out);
    Ok(out)
}

#[inline(never)]
pub fn validate_bot_target(
    raw_target: &str,
    allowed_targets: &[String],
) -> Result<String, BrainError> {
    let host = canonicalize_public_bot_host(raw_target)?;
    if !allowed_targets.iter().any(|allowed| allowed == &host) {
        return Err(BrainError::BotTargetNotAllowed);
    }
    Ok(host)
}

fn is_obfuscated_numeric_v4(host: &str) -> bool {
    if host.parse::<u128>().is_ok() || host.starts_with("0x") {
        return true;
    }
    host.split('.').all(|part| {
        !part.is_empty() && (part.starts_with("0x") || part.bytes().all(|b| b.is_ascii_digit()))
    })
}
