pub mod clash;
mod clash_dialer;
mod clash_group_types;
pub mod clash_groups;
pub mod clash_providers;
pub mod clash_rules;
mod clash_yaml;
pub mod import;
pub mod legacy;
pub mod persistence;
pub mod placeholder;
pub(crate) mod profile_parse;
pub mod security;
pub mod subscription;
pub mod surge;
pub mod uri;
mod wg_amnezia;
pub mod wg_quick;

use std::collections::BTreeMap;
use std::path::Path;

use flx_i18n::canonicalize_bcp47;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use placeholder::{
    filter_routable_proxy_nodes, filter_routable_proxy_nodes_with_registry,
    is_hard_info_placeholder_node, is_info_placeholder_name, is_info_placeholder_node,
    is_placeholder_server, select_default_outbound, select_default_outbound_with_registry,
    select_safe_fallback_outbound,
};
pub use security::{
    LoadRecoveryMeta, MAX_STATE_FILE_BYTES, OutboundNodeView, backup_path_for,
    is_permission_refusal, is_sensitive_transport_option_key, is_valid_profile_bytes,
    load_profile_with_recovery, path_exists_nofollow, read_regular_file_nofollow,
    read_regular_file_nofollow_bounded, sanitize_control_text, sanitize_outbound_node,
    sanitize_profile, strip_reserved_transport_options, write_atomic_restricted_file,
    write_atomic_restricted_file_checked,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RoutingMode {
    #[default]
    Rule,
    Global,
    Direct,
}
impl RoutingMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Global => "global",
            Self::Direct => "direct",
        }
    }

    pub fn parse(s: &str) -> Result<Self, ConfigError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rule" => Ok(Self::Rule),
            "global" => Ok(Self::Global),
            "direct" => Ok(Self::Direct),
            other => Err(ConfigError::InvalidValue {
                field: "mode",
                value: other.to_string(),
            }),
        }
    }
}

/// Traffic capture strategy (defaults to TunAuto).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    #[default]
    TunAuto,
    SystemProxy,
    Mixed,
}

/// Persisted 6-tier authoritative theme preference (never overwritten by OS resolution).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
    Midnight,
    WarmPaper,
    HighContrast,
}

/// Canonical alias for the 6-tier persisted theme preference.
pub type ThemePreference = ThemeMode;

impl ThemeMode {
    pub const ALL: &'static [ThemeMode] = &[
        Self::System,
        Self::Light,
        Self::Dark,
        Self::Midnight,
        Self::WarmPaper,
        Self::HighContrast,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Midnight => "midnight",
            Self::WarmPaper => "warm-paper",
            Self::HighContrast => "high-contrast",
        }
    }

    pub fn parse(s: &str) -> Result<Self, ConfigError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "system" => Ok(Self::System),
            "light" => Ok(Self::Light),
            "dark" => Ok(Self::Dark),
            "midnight" => Ok(Self::Midnight),
            "warm-paper" | "warm_paper" => Ok(Self::WarmPaper),
            "high-contrast" | "high_contrast" => Ok(Self::HighContrast),
            other => Err(ConfigError::InvalidTheme(other.to_string())),
        }
    }

    /// Derive runtime appearance without mutating persisted `ThemeMode::System`.
    pub const fn resolve_effective(self, system_appearance: EffectiveTheme) -> EffectiveTheme {
        match self {
            Self::System => system_appearance,
            Self::Light => EffectiveTheme::Light,
            Self::Dark => EffectiveTheme::Dark,
            Self::Midnight => EffectiveTheme::Midnight,
            Self::WarmPaper => EffectiveTheme::WarmPaper,
            Self::HighContrast => EffectiveTheme::HighContrast,
        }
    }
}

/// Runtime-derived effective theme (never persisted in place of `ThemeMode::System`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum EffectiveTheme {
    #[default]
    Light,
    Dark,
    Midnight,
    WarmPaper,
    HighContrast,
}

/// Supported outbound protocols across `flx-core` and `flx-proto`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboundProtocol {
    Direct,
    Reject,
    Socks5,
    HttpConnect,
    Vless,
    Hysteria2,
    Tuic,
    Shadowsocks,
    Shadowsocks2022,
    Trojan,
    WireGuard,
    Vmess,
    AnyTls,
    Masque,
    Chain,
    OpenVpn,
    OpenConnect,
    IkeV2,
    Ssh,
    Snell,
    NaiveProxy,
    Mieru,
    TrustTunnel,
    Tailscale,
    EasyTier,
    ZeroTier,
    NetBird,
    Nebula,
    L2tpIpsec,
    Pptp,
    SoftEther,
}

impl std::fmt::Debug for OutboundProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl OutboundProtocol {
    /// Returns true if this protocol relies on legacy/weak cryptography and requires an explicit upgrade warning.
    pub const fn is_legacy_weak_crypto(self) -> bool {
        matches!(self, Self::L2tpIpsec | Self::Pptp | Self::SoftEther)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Reject => "reject",
            Self::Socks5 => "socks5",
            Self::HttpConnect => "http_connect",
            Self::Vless => "vless",
            Self::Hysteria2 => "hysteria2",
            Self::Tuic => "tuic",
            Self::Shadowsocks => "shadowsocks",
            Self::Shadowsocks2022 => "shadowsocks_2022",
            Self::Trojan => "trojan",
            Self::WireGuard => "wireguard",
            Self::Vmess => "vmess",
            Self::AnyTls => "anytls",
            Self::Masque => "masque",
            Self::Chain => "chain",
            Self::OpenVpn => "openvpn",
            Self::OpenConnect => "openconnect",
            Self::IkeV2 => "ikev2",
            Self::Ssh => "ssh",
            Self::Snell => "snell",
            Self::NaiveProxy => "naiveproxy",
            Self::Mieru => "mieru",
            Self::TrustTunnel => "trusttunnel",
            Self::Tailscale => "tailscale",
            Self::EasyTier => "easytier",
            Self::ZeroTier => "zerotier",
            Self::NetBird => "netbird",
            Self::Nebula => "nebula",
            Self::L2tpIpsec => "l2tp_ipsec",
            Self::Pptp => "pptp",
            Self::SoftEther => "softether",
        }
    }
}

/// Returns `true` if `name` matches a reserved built-in outbound (`"direct"` or `"reject"`,
/// ASCII case-insensitive) that imported configs and subscriptions MUST NEVER overwrite.
pub fn is_reserved_outbound_name(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.eq_ignore_ascii_case("direct") || trimmed.eq_ignore_ascii_case("reject")
}

/// Declarative outbound node definition (custom redacted `Debug` in `security.rs`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboundNode {
    pub name: String,
    pub protocol: OutboundProtocol,
    pub server: String,
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_ref: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub transport_options: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_rtt_ms: Option<u64>,
}

impl OutboundNode {
    pub fn new(
        name: impl Into<String>,
        protocol: OutboundProtocol,
        server: impl Into<String>,
        port: u16,
        credential_ref: Option<String>,
        transport_options: BTreeMap<String, String>,
    ) -> Self {
        Self {
            name: name.into(),
            protocol,
            server: server.into(),
            port,
            credential_ref,
            transport_options,
            group: None,
            last_rtt_ms: None,
        }
    }

    pub fn builtin(name: &str, protocol: OutboundProtocol) -> Self {
        Self::new(name, protocol, "", 0, None, BTreeMap::new())
    }
}

/// Declarative flx user profile with opinionated optimal defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub mode: RoutingMode,
    pub capture: CaptureMode,
    pub fake_ip: bool,
    pub sniffing: bool,
    pub kill_switch: bool,
    pub theme: ThemeMode,
    /// `"system"` or canonical BCP-47 tag (e.g., `"en"`, `"zh-Hans"`, `"de"`, `"ar-SA"`).
    pub locale: String,
    pub selected_outbound: String,
    pub nodes: Vec<OutboundNode>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            mode: RoutingMode::Rule,
            capture: CaptureMode::TunAuto,
            fake_ip: true,
            sniffing: true,
            kill_switch: true,
            theme: ThemeMode::System,
            locale: "system".to_string(),
            selected_outbound: "direct".to_string(),
            nodes: vec![
                OutboundNode::builtin("direct", OutboundProtocol::Direct),
                OutboundNode::builtin("reject", OutboundProtocol::Reject),
            ],
        }
    }
}

impl Profile {
    /// Validate and normalize a locale preference (`"system"` or canonical BCP-47 tag).
    pub fn validate_locale_pref(raw: &str) -> Result<String, ConfigError> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("system") {
            return Ok("system".to_string());
        }
        canonicalize_bcp47(trimmed).ok_or_else(|| ConfigError::InvalidLocale(raw.to_string()))
    }
    /// Update theme preference strictly within `system | light | dark`.
    pub fn set_theme(&mut self, theme: ThemeMode) {
        self.theme = theme;
    }
    /// Update locale preference after validating `"system"` or BCP-47 tag.
    pub fn set_locale(&mut self, raw: &str) -> Result<String, ConfigError> {
        let validated = Self::validate_locale_pref(raw)?;
        self.locale = validated.clone();
        Ok(validated)
    }

    /// Remove an outbound node by name (refuses `"direct"`; resets `selected_outbound` to `"direct"` if removed).
    pub fn remove_node(&mut self, name: &str) -> Result<bool, ConfigError> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("direct") {
            return Err(ConfigError::InvalidValue {
                field: "name",
                value: if trimmed.is_empty() {
                    "node name cannot be empty".to_string()
                } else {
                    "cannot remove built-in 'direct' outbound".to_string()
                },
            });
        }
        let before = self.nodes.len();
        self.nodes.retain(|n| n.name != trimmed);
        let removed = self.nodes.len() < before;
        if removed && self.selected_outbound == trimmed {
            self.selected_outbound = "direct".to_string();
        }
        Ok(removed)
    }

    /// Save profile atomically to a JSON file with strict `0600` permissions & validated `.bak` (RSI #09).
    pub fn save_to_file(&self, path: &Path) -> Result<(), ConfigError> {
        let body = crate::to_pretty_json_string(self)?;
        write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_profile_bytes)
    }
    /// Load and validate profile from a JSON file with RSI #09 `.bak` recovery & sanitization.
    pub fn load_from_file(path: &Path) -> Result<Self, ConfigError> {
        load_profile_with_recovery(path).map(|(profile, _)| profile)
    }
    /// Load and validate profile, returning explicit `.bak` recovery & sanitization metadata.
    pub fn load_from_file_with_recovery(
        path: &Path,
    ) -> Result<(Self, LoadRecoveryMeta), ConfigError> {
        load_profile_with_recovery(path)
    }
}
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("invalid value for {field}: {value}")]
    InvalidValue { field: &'static str, value: String },
    #[error("invalid theme preference: {0}")]
    InvalidTheme(String),
    #[error("invalid locale preference: {0}")]
    InvalidLocale(String),
    #[error("invalid share URI or config input: {0}")]
    ParseError(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
