//! Fail-closed sensitive domain privacy bypass classifier.

use std::net::{IpAddr, Ipv4Addr};

use serde::{Deserialize, Serialize};

pub use crate::capture::redact::{
    CAPTURE_REDACTED, is_sensitive_header_name, is_sensitive_query_key, looks_like_secret_value,
    redact_header_value, redact_url,
};
use crate::host::{extract_canonical_host, is_loopback_hostname, is_non_global_ipv6};

/// Fail-closed reason why HTTPS decryption and/or rewrite was bypassed for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BypassReason {
    BankingFinance,
    AppleSystem,
    #[serde(rename = "oauth_identity")]
    OAuthIdentity,
    PasswordVault,
    LoopbackOrPrivate,
    CustomBypassList,
    DecryptionDisabled,
    InvalidHost,
}

impl BypassReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BankingFinance => "banking_finance",
            Self::AppleSystem => "apple_system",
            Self::OAuthIdentity => "oauth_identity",
            Self::PasswordVault => "password_vault",
            Self::LoopbackOrPrivate => "loopback_or_private",
            Self::CustomBypassList => "custom_bypass_list",
            Self::DecryptionDisabled => "decryption_disabled",
            Self::InvalidHost => "invalid_host",
        }
    }

    /// Returns `true` for high-sensitivity privacy categories that must NEVER be decrypted,
    /// rewritten, mocked, or replayed with captured credentials.
    pub const fn is_privacy_sensitive(self) -> bool {
        matches!(
            self,
            Self::BankingFinance
                | Self::AppleSystem
                | Self::OAuthIdentity
                | Self::PasswordVault
                | Self::InvalidHost
        )
    }
}

const APPLE_SUFFIXES: &[&str] = &[
    "apple.com",
    "icloud.com",
    "icloud-content.com",
    "me.com",
    "mzstatic.com",
    "aaplimg.com",
    "apple-cloudkit.com",
    "cdn-apple.com",
    "itunes.com",
    "appstore.com",
];

const PASSWORD_VAULT_SUFFIXES: &[&str] = &[
    "1password.com",
    "1password.eu",
    "1password.ca",
    "bitwarden.com",
    "bitwarden.net",
    "lastpass.com",
    "dashlane.com",
    "keepersecurity.com",
    "nordpass.com",
    "proton.me",
    "protonmail.com",
];

const OAUTH_SUFFIXES: &[&str] = &[
    "accounts.google.com",
    "oauth2.googleapis.com",
    "login.microsoftonline.com",
    "login.live.com",
    "auth0.com",
    "okta.com",
    "onelogin.com",
    "duosecurity.com",
    "login.yahoo.com",
    "signin.aws.amazon.com",
    "passport.weibo.com",
    "open.weixin.qq.com",
];

const BANKING_FINANCE_SUFFIXES: &[&str] = &[
    "bankofchina.com",
    "bankcomm.com",
    "icbc.com.cn",
    "ccb.com",
    "abchina.com",
    "cmbchina.com",
    "citicbank.com",
    "cebbank.com",
    "psbc.com",
    "spdb.com.cn",
    "cib.com.cn",
    "pingan.com",
    "alipay.com",
    "tenpay.com",
    "wechatpay.cn",
    "unionpay.com",
    "chase.com",
    "bankofamerica.com",
    "wellsfargo.com",
    "citi.com",
    "citibank.com",
    "hsbc.com",
    "barclays.co.uk",
    "ubs.com",
    "goldmansachs.com",
    "jpmorgan.com",
    "americanexpress.com",
    "visa.com",
    "mastercard.com",
    "paypal.com",
    "stripe.com",
    "adyen.com",
    "squareup.com",
    "wise.com",
    "revolut.com",
    "fidelity.com",
    "schwab.com",
    "vanguard.com",
    "coinbase.com",
    "binance.com",
    "okx.com",
    "kraken.com",
];

const LOCAL_PRIVATE_SUFFIXES: &[&str] =
    &["local", "internal", "lan", "home.arpa", "intranet", "corp"];

const OAUTH_LABELS: &[&str] = &[
    "oauth", "oauth2", "auth", "sso", "login", "signin", "accounts", "identity", "idp", "openid",
    "appleid", "idmsa",
];

const BANK_LABELS: &[&str] = &[
    "bank", "ebank", "mybank", "netbank", "banking", "pay", "payment", "payments", "checkout",
    "billing", "wallet", "treasury",
];

const VAULT_LABELS: &[&str] = &["vault", "passkeys", "passwords", "keychain"];

fn domain_matches_suffix(host: &str, suffix: &str) -> bool {
    let s = suffix.trim().trim_end_matches('.').to_ascii_lowercase();
    !s.is_empty()
        && (host == s
            || host
                .strip_suffix(&s)
                .is_some_and(|prefix| prefix.ends_with('.')))
}

fn is_non_global_ipv4(v4: Ipv4Addr) -> bool {
    let oct = v4.octets();
    let is_this_net = oct[0] == 0;
    let is_cgnat = oct[0] == 100 && (oct[1] & 0xc0) == 64;
    let is_fakeip = oct[0] == 198 && (oct[1] == 18 || oct[1] == 19);
    let is_reserved = oct[0] >= 240;
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_broadcast()
        || is_this_net
        || is_cgnat
        || is_fakeip
        || is_reserved
}

/// Fail-closed check determining whether `raw_host` MUST bypass HTTPS decryption and rewrite.
pub fn check_sensitive_bypass(raw_host: &str, custom_bypass: &[String]) -> Option<BypassReason> {
    let Ok(canonical) = extract_canonical_host(raw_host) else {
        return Some(BypassReason::InvalidHost);
    };
    let host = canonical.to_ascii_lowercase();
    if host.is_empty() {
        return Some(BypassReason::InvalidHost);
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        let non_global = match ip {
            IpAddr::V4(v4) => is_non_global_ipv4(v4),
            IpAddr::V6(v6) => v6
                .to_ipv4_mapped()
                .map_or_else(|| is_non_global_ipv6(v6), is_non_global_ipv4),
        };
        return non_global.then_some(BypassReason::LoopbackOrPrivate);
    }
    if is_loopback_hostname(&host)
        || LOCAL_PRIVATE_SUFFIXES
            .iter()
            .any(|s| domain_matches_suffix(&host, s))
    {
        return Some(BypassReason::LoopbackOrPrivate);
    }
    if APPLE_SUFFIXES
        .iter()
        .any(|s| domain_matches_suffix(&host, s))
    {
        return Some(BypassReason::AppleSystem);
    }
    if PASSWORD_VAULT_SUFFIXES
        .iter()
        .any(|s| domain_matches_suffix(&host, s))
    {
        return Some(BypassReason::PasswordVault);
    }
    if OAUTH_SUFFIXES
        .iter()
        .any(|s| domain_matches_suffix(&host, s))
    {
        return Some(BypassReason::OAuthIdentity);
    }
    if BANKING_FINANCE_SUFFIXES
        .iter()
        .any(|s| domain_matches_suffix(&host, s))
    {
        return Some(BypassReason::BankingFinance);
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.last().copied() == Some("bank") {
        return Some(BypassReason::BankingFinance);
    }
    for label in &labels {
        if VAULT_LABELS.contains(label) {
            return Some(BypassReason::PasswordVault);
        }
        if OAUTH_LABELS.contains(label) {
            return Some(BypassReason::OAuthIdentity);
        }
        if BANK_LABELS.contains(label) || label.contains("bank") {
            return Some(BypassReason::BankingFinance);
        }
    }
    custom_bypass
        .iter()
        .any(|entry| domain_matches_suffix(&host, entry))
        .then_some(BypassReason::CustomBypassList)
}
