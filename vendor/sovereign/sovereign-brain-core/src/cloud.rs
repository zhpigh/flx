//! Cloud provider presets (6 fixed presets + custom_openai), official `/v1/models` &
//! `/v1beta/models` fetching, capability auto-tagging, deprecated model detection, and
//! selective TTFT + tok/s benchmarking via `/usr/bin/curl -K -` (zero argv secrets).

use crate::error::BrainError;
use crate::scanner::default_config_dir_env;
use crate::store::{
    ensure_dir_0700, is_tmp_path, resolve_sovereign_config_dir, write_atomic_0600, BrainStore,
    SecretString, SecretVault,
};
use crate::types::{
    canonical_brand_icon_id, epoch_now_ms, is_external_assistant_endpoint, AccountSlot,
    AccountSlotStatus, BrainConfig, BrainEndpoint, BrainKind, Capability, ModelBenchmark,
    ModelBenchmarkStatus, ModelInfo, NetworkRouteMode, ProviderReasoningParams,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sovereign_proto::Redactor;
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

/// Maximum response bytes read from upstream cloud APIs (1 MiB for `/v1/models` lists).
const MAX_HTTP_RESPONSE_BYTES: usize = 1024 * 1024;

/// Maximum length of redacted upstream error snippets.
const MAX_ERROR_SNIPPET_CHARS: usize = 200;

/// Maximum models allowed in a single selective benchmark call (prevents accidental 100-model burn!).
pub const MAX_SELECTIVE_BENCH_MODELS: usize = 10;

/// Wire protocol family for a cloud provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudProtocol {
    GeminiNative,
    OpenAiCompat,
    AnthropicNative,
}

/// Built-in cloud preset definition aligned with `sovereign.brain.v1` and `lux` brand manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudPreset {
    pub id: String,
    pub display_name: String,
    pub brand_icon_id: Option<String>,
    pub protocol: CloudProtocol,
    pub default_base_url: String,
    pub default_model: String,
    pub default_capabilities: Vec<Capability>,
    pub is_custom: bool,
}

/// Returns the 6 fixed cloud presets in canonical `lux` order (`gemini`, `openai`, `qwen`,
/// `deepseek`, `doubao`, `anthropic`) plus `custom_openai`.
pub fn cloud_presets() -> Vec<CloudPreset> {
    vec![
        CloudPreset {
            id: "gemini".to_string(),
            display_name: "Gemini".to_string(),
            brand_icon_id: canonical_brand_icon_id(BrainKind::CloudApi, "gemini")
                .map(ToString::to_string),
            protocol: CloudProtocol::GeminiNative,
            default_base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            default_model: "gemini-2.5-flash".to_string(),
            default_capabilities: vec![
                Capability::Chat,
                Capability::Fast,
                Capability::Realtime,
                Capability::VisionGui,
                Capability::Speech,
            ],
            is_custom: false,
        },
        CloudPreset {
            id: "openai".to_string(),
            display_name: "OpenAI".to_string(),
            brand_icon_id: canonical_brand_icon_id(BrainKind::CloudApi, "openai")
                .map(ToString::to_string),
            protocol: CloudProtocol::OpenAiCompat,
            default_base_url: "https://api.openai.com/v1".to_string(),
            default_model: "gpt-4o-mini".to_string(),
            default_capabilities: vec![
                Capability::Chat,
                Capability::Fast,
                Capability::Realtime,
                Capability::VisionGui,
                Capability::Speech,
            ],
            is_custom: false,
        },
        CloudPreset {
            id: "qwen".to_string(),
            display_name: "Qwen".to_string(),
            brand_icon_id: canonical_brand_icon_id(BrainKind::CloudApi, "qwen")
                .map(ToString::to_string),
            protocol: CloudProtocol::OpenAiCompat,
            default_base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".to_string(),
            default_model: "qwen-plus".to_string(),
            default_capabilities: vec![
                Capability::Chat,
                Capability::Fast,
                Capability::Realtime,
                Capability::VisionGui,
            ],
            is_custom: false,
        },
        CloudPreset {
            id: "deepseek".to_string(),
            display_name: "DeepSeek".to_string(),
            brand_icon_id: canonical_brand_icon_id(BrainKind::CloudApi, "deepseek")
                .map(ToString::to_string),
            protocol: CloudProtocol::OpenAiCompat,
            default_base_url: "https://api.deepseek.com/v1".to_string(),
            default_model: "deepseek-chat".to_string(),
            default_capabilities: vec![Capability::Chat, Capability::Fast],
            is_custom: false,
        },
        CloudPreset {
            id: "doubao".to_string(),
            display_name: "豆包".to_string(),
            brand_icon_id: canonical_brand_icon_id(BrainKind::CloudApi, "doubao")
                .map(ToString::to_string),
            protocol: CloudProtocol::OpenAiCompat,
            default_base_url: "https://ark.cn-beijing.volces.com/api/v3".to_string(),
            default_model: "doubao-1-5-pro-32k-250115".to_string(),
            default_capabilities: vec![
                Capability::Chat,
                Capability::Fast,
                Capability::Realtime,
                Capability::VisionGui,
            ],
            is_custom: false,
        },
        CloudPreset {
            id: "anthropic".to_string(),
            display_name: "Anthropic".to_string(),
            brand_icon_id: canonical_brand_icon_id(BrainKind::CloudApi, "anthropic")
                .map(ToString::to_string),
            protocol: CloudProtocol::AnthropicNative,
            default_base_url: "https://api.anthropic.com/v1".to_string(),
            default_model: "claude-sonnet-4-20250514".to_string(),
            default_capabilities: vec![Capability::Chat, Capability::Fast, Capability::VisionGui],
            is_custom: false,
        },
        CloudPreset {
            id: "custom_openai".to_string(),
            display_name: "自定义兼容接口".to_string(),
            brand_icon_id: None,
            protocol: CloudProtocol::OpenAiCompat,
            default_base_url: String::new(),
            default_model: String::new(),
            default_capabilities: vec![Capability::Chat],
            is_custom: true,
        },
    ]
}

/// Finds a built-in cloud preset by ID (case-insensitive).
pub fn find_cloud_preset(preset_id: &str) -> Option<CloudPreset> {
    let norm = preset_id.trim().to_ascii_lowercase();
    cloud_presets().into_iter().find(|p| p.id == norm)
}

/// Resolves wire protocol for a provider string.
pub fn protocol_for_provider(provider: &str) -> CloudProtocol {
    match provider.trim().to_ascii_lowercase().as_str() {
        "gemini" | "gemini-live" | "google" => CloudProtocol::GeminiNative,
        "anthropic" | "claude" => CloudProtocol::AnthropicNative,
        _ => CloudProtocol::OpenAiCompat,
    }
}

/// Returns authentic curated selectable models for any Cloud Provider preset.
/// Used for initial population and graceful fallback so configured cloud endpoints NEVER have `models: []`.
pub fn curated_cloud_models(provider: &str) -> Vec<ModelInfo> {
    let norm = provider.trim().to_ascii_lowercase();
    let ids: &[&str] = match norm.as_str() {
        "gemini" | "gemini-live" | "google" => {
            &["gemini-2.5-flash", "gemini-2.5-pro", "gemini-4-neon"]
        }
        "openai" | "openai-realtime" => &["gpt-4o-mini", "gpt-4.1", "gpt-5.2-codex", "o4-mini"],
        "qwen" | "qwen-omni-realtime" => {
            &["qwen-plus", "qwen-max", "qwen3-coder-plus", "qwen-turbo"]
        }
        "deepseek" => &["deepseek-chat", "deepseek-reasoner"],
        "doubao" | "doubao-rtc" => &[
            "doubao-1-5-pro-32k-250115",
            "doubao-1-5-thinking-pro-250415",
        ],
        "anthropic" | "claude" => &["claude-sonnet-4-5", "claude-opus-4-1", "claude-haiku-4-5"],
        _ => &["gpt-4o-mini"],
    };
    ids.iter()
        .map(|mid| ModelInfo {
            id: (*mid).to_string(),
            display_name: (*mid).to_string(),
            capabilities: infer_model_capabilities(&norm, mid),
            supports_reasoning: infer_supports_reasoning(&norm, mid),
            deprecated: false,
            suggested_replacement: None,
            benchmark: None,
        })
        .collect()
}

/// Builds a new [`BrainEndpoint`] from a cloud preset with strict URL/model validation.
#[allow(clippy::too_many_arguments)]
pub fn build_cloud_endpoint(
    preset_id: &str,
    endpoint_id_override: Option<String>,
    display_name_override: Option<String>,
    base_url_override: Option<String>,
    model_id_override: Option<String>,
    vault_key_ref: String,
    slot_label: Option<String>,
    network_route: NetworkRouteMode,
) -> Result<BrainEndpoint, BrainError> {
    let preset = find_cloud_preset(preset_id).ok_or_else(|| {
        BrainError::InvalidArgument(format!(
            "unknown cloud preset {preset_id:?}; expected one of gemini, openai, qwen, deepseek, doubao, anthropic, custom_openai"
        ))
    })?;

    let raw_url = base_url_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| preset.default_base_url.clone());
    let validated_url = validate_cloud_base_url(&raw_url)?;

    let mut selected_model = match model_id_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(m) => Some(validate_model_name(&m)?),
        None if !preset.default_model.is_empty() => Some(preset.default_model.clone()),
        None => None,
    };

    let endpoint_id = endpoint_id_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("cloud-{}", preset.id));

    let display_name = display_name_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| preset.display_name.clone());

    let mut models = Vec::new();
    let mut capabilities = preset.default_capabilities.clone();
    if let Some(ref mid) = selected_model {
        let caps = infer_model_capabilities(&preset.id, mid);
        for c in &caps {
            if !capabilities.contains(c) {
                capabilities.push(*c);
            }
        }
        models.push(ModelInfo {
            id: mid.clone(),
            display_name: mid.clone(),
            capabilities: caps,
            supports_reasoning: infer_supports_reasoning(&preset.id, mid),
            deprecated: false,
            suggested_replacement: None,
            benchmark: None,
        });
    }
    for curated in curated_cloud_models(&preset.id) {
        if !models.iter().any(|m| m.id == curated.id) {
            for c in &curated.capabilities {
                if !capabilities.contains(c) {
                    capabilities.push(*c);
                }
            }
            models.push(curated);
        }
    }
    if selected_model.is_none() {
        selected_model = models.first().map(|m| m.id.clone());
    }

    let slot = AccountSlot {
        slot_id: "slot-primary".to_string(),
        label: slot_label
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "主账号".to_string()),
        config_dir_env: None,
        config_dir_path: None,
        vault_key_ref: Some(vault_key_ref),
        status: AccountSlotStatus::Active,
        failure_count: 0,
        last_used_epoch_ms: None,
    };

    Ok(BrainEndpoint {
        id: endpoint_id,
        display_name,
        kind: BrainKind::CloudApi,
        provider: preset.id,
        brand_icon_id: preset.brand_icon_id,
        enabled: true,
        base_url: Some(validated_url),
        binary_path: None,
        selected_model_id: selected_model,
        models,
        capabilities,
        account_slots: vec![slot],
        network_route,
        external_guardrail: None,
        installed: true,
        logged_in: true,
    })
}

/// Strictly validates a cloud API base URL against SSRF and protocol smuggling
/// (RSI #36 Defense ②):
/// - Strictly requires `https://` (rejects plaintext `http://`, `file://`, etc.)
/// - Rejects userinfo (`user@host`), whitespace, control chars, quotes, backslashes, `?`, `#`
/// - Normalizes and rejects trailing-dot internal/loopback/metadata domains (`localhost.`,
///   `127.0.0.1.`, `metadata.google.internal.`, `*.local.`, `*.internal.`)
/// - Rejects IPv6 loopback/unspecified/ULA/link-local/multicast and IPv4-mapped/translated IPv6
///   (`::ffff:127.0.0.1`, `::ffff:7f00:1`, `::ffff:10.0.0.1`, `::ffff:169.254.169.254`,
///   `::ffff:0:127.0.0.1`, `::1`, `::`, `fe80::`, `fc00::`/`fd00::`)
/// - Rejects non-standard IPv4 SSRF encodings (single-integer decimal, short/abbreviated IPv4,
///   hex/octal segments) and ALL non-public IPv4 ranges (`0/8`, `10/8`, `100.64/10`, `127/8`,
///   `169.254/16`, `172.16/12`, `192.168/16`, `224/4`, `240/4`)
/// - Rejects cloud metadata hostnames (`metadata.google.internal`, `metadata.goog`, `instance-data`)
pub fn validate_safe_cloud_url(url: &str) -> Result<String, BrainError> {
    if url
        .chars()
        .any(|c| c.is_control() || c == '"' || c == '\'' || c == '\\')
    {
        return Err(BrainError::InsecureUrl {
            reason: "cloud base_url contains forbidden control, quote, or backslash characters"
                .to_string(),
        });
    }
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(BrainError::InsecureUrl {
            reason: "cloud base_url must not be empty".to_string(),
        });
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err(BrainError::InsecureUrl {
            reason: "cloud base_url must not contain whitespace".to_string(),
        });
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err(BrainError::InsecureUrl {
            reason: "cloud base_url must not contain query (?) or fragment (#) components"
                .to_string(),
        });
    }
    if !trimmed.starts_with("https://") {
        return Err(BrainError::InsecureUrl {
            reason: format!(
                "cloud base_url must use strictly https:// (plaintext http:// and other schemes are forbidden): {trimmed:?}"
            ),
        });
    }
    let rest = &trimmed["https://".len()..];
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(BrainError::InsecureUrl {
            reason: format!("cloud base_url has invalid host/authority: {trimmed:?}"),
        });
    }

    if let Some(after_open) = authority.strip_prefix('[') {
        let Some(end) = after_open.find(']') else {
            return Err(BrainError::InsecureUrl {
                reason: format!("cloud base_url has unclosed IPv6 bracket: {trimmed:?}"),
            });
        };
        let ip_part = &after_open[..end];
        let tail = &after_open[end + 1..];
        if !tail.is_empty() {
            let Some(port_str) = tail.strip_prefix(':') else {
                return Err(BrainError::InsecureUrl {
                    reason: format!("cloud base_url has invalid authority suffix: {trimmed:?}"),
                });
            };
            validate_port(port_str, trimmed)?;
        }
        if ip_part.contains('%') {
            return Err(BrainError::InsecureUrl {
                reason: format!("IPv6 zone identifier is forbidden in cloud URL: {trimmed:?}"),
            });
        }
        let ipv6 = ip_part
            .parse::<Ipv6Addr>()
            .map_err(|_| BrainError::InsecureUrl {
                reason: format!("invalid IPv6 literal in cloud URL: {trimmed:?}"),
            })?;
        if is_non_public_ipv6(ipv6) {
            return Err(BrainError::InsecureUrl {
                reason: format!(
                    "SSRF blocked: non-public or IPv4-mapped private IPv6 host {ip_part:?}"
                ),
            });
        }
        return Ok(trimmed.to_string());
    }

    if authority.contains('[') || authority.contains(']') {
        return Err(BrainError::InsecureUrl {
            reason: format!("malformed bracket in cloud base_url authority: {trimmed:?}"),
        });
    }

    let (host_raw, port_opt) = match authority.split_once(':') {
        Some((h, p)) => {
            if p.contains(':') {
                return Err(BrainError::InsecureUrl {
                    reason: format!("unbracketed IPv6 or extra colon in authority: {trimmed:?}"),
                });
            }
            (h, Some(p))
        }
        None => (authority, None),
    };
    if let Some(port_str) = port_opt {
        validate_port(port_str, trimmed)?;
    }
    if host_raw.is_empty() {
        return Err(BrainError::InsecureUrl {
            reason: format!("cloud base_url host must not be empty: {trimmed:?}"),
        });
    }

    let host_lower = host_raw.to_ascii_lowercase();
    if host_lower.starts_with('.') || host_lower.contains("..") {
        return Err(BrainError::InsecureUrl {
            reason: format!("cloud base_url host has empty DNS label: {trimmed:?}"),
        });
    }
    let had_trailing_dot = host_lower.ends_with('.');
    let stripped = host_lower.trim_end_matches('.');
    if stripped.is_empty() {
        return Err(BrainError::InsecureUrl {
            reason: format!("cloud base_url host is empty after normalization: {trimmed:?}"),
        });
    }

    if is_forbidden_internal_hostname(stripped) {
        return Err(BrainError::InsecureUrl {
            reason: format!("SSRF blocked: forbidden loopback/internal/metadata host {host_raw:?}"),
        });
    }

    match parse_ipv4_ssrf_forms(stripped) {
        Ipv4SsrfParse::Standard(ip) => {
            if had_trailing_dot || is_non_public_ipv4(ip) {
                return Err(BrainError::InsecureUrl {
                    reason: format!(
                        "SSRF blocked: non-public or trailing-dot IPv4 host {host_raw:?}"
                    ),
                });
            }
            return Ok(trimmed.to_string());
        }
        Ipv4SsrfParse::NonStandard(ip) => {
            return Err(BrainError::InsecureUrl {
                reason: format!(
                    "SSRF blocked: non-standard IPv4 encoding {host_raw:?} (resolved to {ip})"
                ),
            });
        }
        Ipv4SsrfParse::MalformedNumeric => {
            return Err(BrainError::InsecureUrl {
                reason: format!("SSRF blocked: malformed numeric IPv4 host {host_raw:?}"),
            });
        }
        Ipv4SsrfParse::NotNumeric => {}
    }

    // Domain host must be a multi-label public DNS name with valid ASCII hostname labels.
    if !stripped.contains('.') {
        return Err(BrainError::InsecureUrl {
            reason: format!(
                "SSRF blocked: single-label non-FQDN host {host_raw:?} is forbidden for cloud APIs"
            ),
        });
    }
    for label in stripped.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(BrainError::InsecureUrl {
                reason: format!("invalid DNS label in cloud base_url host: {host_raw:?}"),
            });
        }
    }

    Ok(trimmed.to_string())
}

/// Backward-compatible alias for [`validate_safe_cloud_url`].
pub fn validate_cloud_base_url(url: &str) -> Result<String, BrainError> {
    validate_safe_cloud_url(url)
}

fn validate_port(port_str: &str, full_url: &str) -> Result<u16, BrainError> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BrainError::InsecureUrl {
            reason: format!("invalid port {port_str:?} in cloud base_url: {full_url:?}"),
        });
    }
    let port = port_str
        .parse::<u16>()
        .map_err(|_| BrainError::InsecureUrl {
            reason: format!("out-of-range port {port_str:?} in cloud base_url: {full_url:?}"),
        })?;
    if port == 0 {
        return Err(BrainError::InsecureUrl {
            reason: format!("port 0 is forbidden in cloud base_url: {full_url:?}"),
        });
    }
    Ok(port)
}

fn is_forbidden_internal_hostname(normalized_no_trailing_dot: &str) -> bool {
    matches!(
        normalized_no_trailing_dot,
        "localhost"
            | "metadata"
            | "metadata.goog"
            | "metadata.google.internal"
            | "metadata.aws.internal"
            | "metadata.azure.com"
            | "instance-data"
    ) || normalized_no_trailing_dot.ends_with(".localhost")
        || normalized_no_trailing_dot.ends_with(".local")
        || normalized_no_trailing_dot.ends_with(".internal")
        || normalized_no_trailing_dot.ends_with(".localdomain")
        || normalized_no_trailing_dot.ends_with(".home.arpa")
        || normalized_no_trailing_dot.ends_with(".lan")
        || normalized_no_trailing_dot.ends_with(".intranet")
        || normalized_no_trailing_dot.ends_with(".corp")
}

fn is_non_public_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    // 0.0.0.0/8 (this network / unspecified)
    o[0] == 0
        // 10.0.0.0/8 (RFC 1918 private)
        || o[0] == 10
        // 100.64.0.0/10 (RFC 6598 CGNAT)
        || (o[0] == 100 && (o[1] & 0xc0) == 64)
        // 127.0.0.0/8 (loopback)
        || o[0] == 127
        // 169.254.0.0/16 (link-local & cloud metadata 169.254.169.254)
        || (o[0] == 169 && o[1] == 254)
        // 172.16.0.0/12 (RFC 1918 private)
        || (o[0] == 172 && (o[1] & 0xf0) == 16)
        // 192.0.0.0/24 (IETF protocol assignments) & 192.0.2.0/24 (TEST-NET-1)
        || (o[0] == 192 && o[1] == 0 && (o[2] == 0 || o[2] == 2))
        // 192.168.0.0/16 (RFC 1918 private)
        || (o[0] == 192 && o[1] == 168)
        // 198.18.0.0/15 (benchmarking) & 198.51.100.0/24 (TEST-NET-2)
        || (o[0] == 198 && ((o[1] & 0xfe) == 18 || (o[1] == 51 && o[2] == 100)))
        // 203.0.113.0/24 (TEST-NET-3)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
        // 224.0.0.0/4 (multicast) & 240.0.0.0/4 (reserved & broadcast 255.255.255.255)
        || o[0] >= 224
}

fn is_non_public_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return true;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_non_public_ipv4(v4);
    }
    let seg = ip.segments();
    // IPv4-translated (SIIT) ::ffff:0:a.b.c.d
    if seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0xffff && seg[5] == 0 {
        let v4 = Ipv4Addr::new(
            (seg[6] >> 8) as u8,
            (seg[6] & 0xff) as u8,
            (seg[7] >> 8) as u8,
            (seg[7] & 0xff) as u8,
        );
        return is_non_public_ipv4(v4);
    }
    // NAT64 well-known prefix 64:ff9b::/96 and local-use 64:ff9b:1::/48
    if seg[0] == 0x0064 && seg[1] == 0xff9b {
        if seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0 {
            let v4 = Ipv4Addr::new(
                (seg[6] >> 8) as u8,
                (seg[6] & 0xff) as u8,
                (seg[7] >> 8) as u8,
                (seg[7] & 0xff) as u8,
            );
            return is_non_public_ipv4(v4);
        }
        return true;
    }
    // Deprecated IPv4-compatible ::a.b.c.d
    if seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0 {
        let v4 = Ipv4Addr::new(
            (seg[6] >> 8) as u8,
            (seg[6] & 0xff) as u8,
            (seg[7] >> 8) as u8,
            (seg[7] & 0xff) as u8,
        );
        return is_non_public_ipv4(v4);
    }
    // 6to4 2002::/16 embedding IPv4
    if seg[0] == 0x2002 {
        let v4 = Ipv4Addr::new(
            (seg[1] >> 8) as u8,
            (seg[1] & 0xff) as u8,
            (seg[2] >> 8) as u8,
            (seg[2] & 0xff) as u8,
        );
        return is_non_public_ipv4(v4);
    }
    // fc00::/7 (Unique Local Address: fc00:: / fd00::)
    if (seg[0] & 0xfe00) == 0xfc00 {
        return true;
    }
    // fe80::/10 (Link-Local) & fec0::/10 (Site-Local)
    if (seg[0] & 0xffc0) == 0xfe80 || (seg[0] & 0xffc0) == 0xfec0 {
        return true;
    }
    // 100::/64 (Discard-Only) & 2001:db8::/32 (Documentation)
    if (seg[0] == 0x0100 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0)
        || (seg[0] == 0x2001 && seg[1] == 0x0db8)
    {
        return true;
    }
    false
}

enum Ipv4SsrfParse {
    Standard(Ipv4Addr),
    NonStandard(Ipv4Addr),
    MalformedNumeric,
    NotNumeric,
}

fn looks_numeric_ipv4_part(part: &str) -> bool {
    if part.is_empty() {
        return false;
    }
    if let Some(hex_tail) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
        !hex_tail.is_empty() && hex_tail.bytes().all(|b| b.is_ascii_hexdigit())
    } else {
        part.bytes().all(|b| b.is_ascii_digit())
    }
}

fn parse_inet_aton_part(part: &str) -> Option<(u64, bool)> {
    if let Some(hex_tail) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
        let v = u64::from_str_radix(hex_tail, 16).ok()?;
        Some((v, true))
    } else if part.len() > 1 && part.starts_with('0') {
        let v = u64::from_str_radix(part, 8).ok()?;
        Some((v, true))
    } else {
        let v = part.parse::<u64>().ok()?;
        Some((v, false))
    }
}

/// Parses standard and POSIX `inet_aton` non-standard IPv4 host forms (single integer,
/// short 2/3-part forms, hex `0x...`, octal `0...`) to prevent SSRF bypasses.
fn parse_ipv4_ssrf_forms(host: &str) -> Ipv4SsrfParse {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return Ipv4SsrfParse::NotNumeric;
    }
    // If all parts look numeric (or last part looks numeric in a 1..4 part host with numeric parts),
    // parse strictly as IPv4 (standard or non-standard).
    if !parts.iter().all(|p| looks_numeric_ipv4_part(p)) {
        return Ipv4SsrfParse::NotNumeric;
    }

    let mut vals = Vec::with_capacity(parts.len());
    let mut non_standard = parts.len() != 4;
    for p in &parts {
        let Some((v, is_alt_radix)) = parse_inet_aton_part(p) else {
            return Ipv4SsrfParse::MalformedNumeric;
        };
        if is_alt_radix {
            non_standard = true;
        }
        vals.push(v);
    }

    let addr_u32: u32 = match vals.as_slice() {
        [a] if *a <= u32::MAX as u64 => *a as u32,
        [a, b] if *a <= 255 && *b <= 0x00ff_ffff => ((*a as u32) << 24) | (*b as u32),
        [a, b, c] if *a <= 255 && *b <= 255 && *c <= 0xffff => {
            ((*a as u32) << 24) | ((*b as u32) << 16) | (*c as u32)
        }
        [a, b, c, d] if *a <= 255 && *b <= 255 && *c <= 255 && *d <= 255 => {
            ((*a as u32) << 24) | ((*b as u32) << 16) | ((*c as u32) << 8) | (*d as u32)
        }
        _ => return Ipv4SsrfParse::MalformedNumeric,
    };

    let ip = Ipv4Addr::from(addr_u32);
    if non_standard {
        Ipv4SsrfParse::NonStandard(ip)
    } else {
        Ipv4SsrfParse::Standard(ip)
    }
}

/// Normalizes a cloud base URL for identity comparison: trims whitespace & trailing slashes,
/// lowercases scheme + host/authority while preserving path casing.
pub fn normalize_cloud_base_url_for_compare(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        if let Some(idx) = rest.find('/') {
            let auth = rest[..idx].to_ascii_lowercase();
            let path = &rest[idx..];
            return format!("https://{auth}{path}");
        }
        return format!("https://{}", rest.to_ascii_lowercase());
    }
    trimmed.to_string()
}

/// Returns `true` if `ep` has any bound `vault_key_ref` on its primary or backup slots.
pub fn endpoint_has_bound_vault_key(ep: &BrainEndpoint) -> bool {
    ep.account_slots.iter().any(|s| {
        s.vault_key_ref
            .as_deref()
            .is_some_and(|r| !r.trim().is_empty())
    })
}

/// RSI #36 Defense ①: Checks whether changing `existing`'s `base_url` would silently reuse
/// old `vault.enc` credentials against a different host.
/// Returns `Ok(true)` if `base_url` actually changed (and a replacement primary key is allowed),
/// `Ok(false)` if `base_url` did not change, or `Err(BrainError::BaseUrlKeyRebindRequired)` if
/// changing `base_url` without rebinding the primary API key.
pub fn check_base_url_key_transition(
    existing: &BrainEndpoint,
    validated_new_url: Option<&str>,
    has_new_api_key: bool,
    add_backup: bool,
) -> Result<bool, BrainError> {
    let Some(new_url) = validated_new_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(false);
    };
    let old_norm = existing
        .base_url
        .as_deref()
        .map(normalize_cloud_base_url_for_compare)
        .unwrap_or_default();
    let new_norm = normalize_cloud_base_url_for_compare(new_url);
    if old_norm.is_empty() || old_norm == new_norm {
        return Ok(false);
    }
    if endpoint_has_bound_vault_key(existing) {
        if !has_new_api_key {
            return Err(BrainError::BaseUrlKeyRebindRequired {
                reason: format!(
                    "endpoint {:?} changed base_url ({old_norm:?} -> {new_norm:?}) without a new api_key; provide a new API key or unbind old vault keys first",
                    existing.id
                ),
            });
        }
        if add_backup {
            return Err(BrainError::BaseUrlKeyRebindRequired {
                reason: format!(
                    "endpoint {:?} cannot add a backup key while changing base_url ({old_norm:?} -> {new_norm:?}) because the primary slot still holds an old-host key",
                    existing.id
                ),
            });
        }
    }
    Ok(true)
}

/// Patch input for transactional cloud endpoint creation / partial update (RSI #36 Defenses ①②③).
///
/// Invariants:
/// - Validates ALL fields (URL SSRF, model name, preset, base_url key transition, full `BrainConfig`)
///   BEFORE touching `vault.enc` or `brains.json` (0-byte mutation on validation failure!).
/// - Partial updates preserve existing `provider` (including `custom_openai`), `base_url`,
///   `network_route`, `selected_model_id`, `models`, and `display_name` when omitted.
/// - Changing `base_url` with a new primary key explicitly unbinds & deletes stale backup keys.
#[derive(Debug, Clone)]
pub struct CloudEndpointUpdate {
    pub endpoint_id: String,
    pub provider_hint: String,
    pub display_name: Option<String>,
    pub base_url: Option<String>,
    pub model_id: Option<String>,
    pub network_route: Option<NetworkRouteMode>,
    pub slot_label: Option<String>,
    pub api_key: Option<SecretString>,
    pub add_backup: bool,
}

/// Result of [`apply_cloud_endpoint_update`].
#[derive(Debug, Clone)]
pub struct CloudEndpointUpdateReceipt {
    pub endpoint: BrainEndpoint,
    pub key_ref_written: Option<String>,
    pub key_hint: Option<String>,
    pub cleared_stale_key_refs: Vec<String>,
    pub base_url_changed: bool,
}

/// Validates and atomically applies a cloud endpoint create/update to `cfg` + `store`,
/// strictly validating EVERYTHING before modifying `vault.enc` or `brains.json`.
pub fn apply_cloud_endpoint_update(
    cfg: &mut BrainConfig,
    store: &BrainStore,
    update: CloudEndpointUpdate,
) -> Result<CloudEndpointUpdateReceipt, BrainError> {
    let ep_id = update.endpoint_id.trim().to_string();
    if ep_id.is_empty() {
        return Err(BrainError::InvalidArgument(
            "endpoint_id must not be empty".to_string(),
        ));
    }

    // 1. Validate URL and model name UPFRONT before touching any disk or vault state!
    let validated_url = match update
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(validate_safe_cloud_url(raw)?),
        None => None,
    };
    let validated_model = match update
        .model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(validate_model_name(raw)?),
        None => None,
    };
    let clean_api_key = update.api_key.filter(|s| !s.as_str().trim().is_empty());
    let has_new_key = clean_api_key.is_some();

    // 2. Stage full BrainConfig mutation in memory so validation failure leaves cfg & vault untouched.
    let mut staged_cfg = cfg.clone();
    let mut cleared_stale_key_refs = Vec::new();
    let mut base_url_changed = false;
    let target_key_ref: Option<String>;

    if let Some(ep) = staged_cfg.find_endpoint_mut(&ep_id) {
        if ep.kind != BrainKind::CloudApi {
            return Err(BrainError::InvalidArgument(format!(
                "endpoint {:?} is not a cloud_api endpoint",
                ep_id
            )));
        }

        // Defense ①: refuse silent reuse of old vault keys when base_url changes!
        base_url_changed = check_base_url_key_transition(
            ep,
            validated_url.as_deref(),
            has_new_key,
            update.add_backup,
        )?;

        if let Some(ref url) = validated_url {
            ep.base_url = Some(url.clone());
        }
        if let Some(name) = update
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            ep.display_name = name.to_string();
        }
        if let Some(route) = update.network_route {
            ep.network_route = route;
        }
        if let Some(ref mid) = validated_model {
            ep.selected_model_id = Some(mid.clone());
            if !ep.models.iter().any(|m| m.id == *mid) {
                let caps = infer_model_capabilities(&ep.provider, mid);
                for c in &caps {
                    if !ep.capabilities.contains(c) {
                        ep.capabilities.push(*c);
                    }
                }
                ep.models.push(ModelInfo {
                    id: mid.clone(),
                    display_name: mid.clone(),
                    capabilities: caps,
                    supports_reasoning: infer_supports_reasoning(&ep.provider, mid),
                    deprecated: false,
                    suggested_replacement: None,
                    benchmark: None,
                });
            }
        }

        // If base_url changed, unbind & schedule deletion of ALL stale backup slot vault keys!
        if base_url_changed {
            for slot in ep.account_slots.iter_mut().skip(1) {
                if let Some(old_ref) = slot.vault_key_ref.take() {
                    cleared_stale_key_refs.push(old_ref);
                }
            }
            if ep.account_slots.len() > 1 {
                ep.account_slots.truncate(1);
            }
            if !has_new_key {
                if let Some(first) = ep.account_slots.first_mut() {
                    if let Some(old_ref) = first.vault_key_ref.take() {
                        cleared_stale_key_refs.push(old_ref);
                    }
                }
                ep.logged_in = false;
            }
        }

        if has_new_key {
            if update.add_backup {
                let slot_idx = ep.account_slots.len() + 1;
                let slot_id = format!("slot-backup-{slot_idx}");
                let kref = format!("{ep_id}:{slot_id}");
                let label = update
                    .slot_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| format!("备用密钥 {slot_idx}"));
                ep.account_slots.push(AccountSlot {
                    slot_id,
                    label,
                    config_dir_env: None,
                    config_dir_path: None,
                    vault_key_ref: Some(kref.clone()),
                    status: AccountSlotStatus::Standby,
                    failure_count: 0,
                    last_used_epoch_ms: None,
                });
                ep.logged_in = true;
                target_key_ref = Some(kref);
            } else {
                let kref = format!("{ep_id}:slot-primary");
                if let Some(first) = ep.account_slots.first_mut() {
                    first.vault_key_ref = Some(kref.clone());
                    if let Some(lbl) = update
                        .slot_label
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        first.label = lbl.to_string();
                    }
                } else {
                    ep.account_slots.push(AccountSlot {
                        slot_id: "slot-primary".to_string(),
                        label: update
                            .slot_label
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("主账号")
                            .to_string(),
                        config_dir_env: None,
                        config_dir_path: None,
                        vault_key_ref: Some(kref.clone()),
                        status: AccountSlotStatus::Active,
                        failure_count: 0,
                        last_used_epoch_ms: None,
                    });
                }
                ep.logged_in = true;
                target_key_ref = Some(kref);
            }
        } else {
            target_key_ref = None;
        }
        staged_cfg.bump_revision();
    } else {
        let kref = format!("{ep_id}:slot-primary");
        let mut ep = build_cloud_endpoint(
            &update.provider_hint,
            Some(ep_id.clone()),
            update.display_name,
            validated_url,
            validated_model,
            kref.clone(),
            update.slot_label,
            update
                .network_route
                .unwrap_or(NetworkRouteMode::FollowFlxSmart),
        )?;
        if !has_new_key {
            if let Some(first) = ep.account_slots.first_mut() {
                first.vault_key_ref = None;
            }
            ep.logged_in = false;
            target_key_ref = None;
        } else {
            target_key_ref = Some(kref);
        }
        staged_cfg.upsert_endpoint(ep);
    }

    // 3. Validate the complete staged BrainConfig BEFORE writing a single byte to vault.enc!
    staged_cfg.validate()?;

    // 4. Commit vault mutations ONLY after every validation check passed.
    for stale_ref in &cleared_stale_key_refs {
        let _ = store.vault().delete(stale_ref);
    }
    let mut key_hint = None;
    if let (Some(ref kref), Some(ref secret)) = (&target_key_ref, &clean_api_key) {
        let trimmed_secret = SecretString::new(secret.as_str().trim().to_string());
        let mask = trimmed_secret.mask_hint();
        store.set_secret(kref, &trimmed_secret)?;
        if !mask.is_empty() {
            key_hint = Some(mask);
        }
    }

    let endpoint = staged_cfg
        .find_endpoint(&ep_id)
        .cloned()
        .expect("staged endpoint just inserted/updated");
    *cfg = staged_cfg;

    Ok(CloudEndpointUpdateReceipt {
        endpoint,
        key_ref_written: target_key_ref,
        key_hint,
        cleared_stale_key_refs,
        base_url_changed,
    })
}

/// Receipt returned by [`edit_endpoint`].
pub type EndpointEditReceipt = CloudEndpointUpdateReceipt;

/// Transactional edit API for ANY endpoint (`CloudApi`, `LocalTool`, or `ExternalAgent`):
/// - For `CloudApi`: enforces SSRF [`validate_safe_cloud_url`] AND forbids silent `vault.enc`
///   key reuse on `base_url` change (unbinding stale backup keys when rebinding with a new key).
/// - For `LocalTool`: enforces strictly loopback `base_url` if supplied (`LOCAL_ONLY_EGRESS_FORBIDDEN`).
/// - For `ExternalAgent`: enforces `https://` or loopback `base_url` if supplied.
/// - Validates the entire staged [`BrainConfig`] BEFORE mutating `vault.enc` or `cfg`.
#[allow(clippy::too_many_arguments)]
pub fn edit_endpoint(
    cfg: &mut BrainConfig,
    store: &BrainStore,
    endpoint_id: &str,
    display_name: Option<String>,
    base_url: Option<String>,
    api_key_opt: Option<SecretString>,
    enabled: Option<bool>,
    network_route: Option<NetworkRouteMode>,
) -> Result<EndpointEditReceipt, BrainError> {
    let ep_id = endpoint_id.trim();
    if ep_id.is_empty() {
        return Err(BrainError::InvalidArgument(
            "endpoint_id must not be empty".to_string(),
        ));
    }
    let existing = cfg
        .find_endpoint(ep_id)
        .cloned()
        .ok_or_else(|| BrainError::EndpointNotFound(ep_id.to_string()))?;

    if existing.kind == BrainKind::CloudApi {
        let mut staged = cfg.clone();
        let receipt = apply_cloud_endpoint_update(
            &mut staged,
            store,
            CloudEndpointUpdate {
                endpoint_id: ep_id.to_string(),
                provider_hint: existing.provider.clone(),
                display_name,
                base_url,
                model_id: None,
                network_route,
                slot_label: None,
                api_key: api_key_opt,
                add_backup: false,
            },
        )?;
        if let Some(en) = enabled {
            staged.set_endpoint_enabled(ep_id, en)?;
        }
        let endpoint = staged
            .find_endpoint(ep_id)
            .cloned()
            .expect("edited cloud endpoint exists");
        *cfg = staged;
        return Ok(EndpointEditReceipt {
            endpoint,
            key_ref_written: receipt.key_ref_written,
            key_hint: receipt.key_hint,
            cleared_stale_key_refs: receipt.cleared_stale_key_refs,
            base_url_changed: receipt.base_url_changed,
        });
    }

    // LocalTool or ExternalAgent transactional edit.
    let mut staged = cfg.clone();
    let validated_url = match base_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if existing.kind == BrainKind::LocalTool {
                if !is_loopback_url(raw) {
                    return Err(BrainError::LocalOnlyEgressForbidden {
                        reason: format!("local endpoint base_url must be loopback, got {raw:?}"),
                    });
                }
                Some(raw.trim_end_matches('/').to_string())
            } else if is_loopback_url(raw) {
                Some(raw.trim_end_matches('/').to_string())
            } else {
                Some(validate_safe_cloud_url(raw)?)
            }
        }
        None => None,
    };

    let mut base_url_changed = false;
    {
        let ep = staged
            .find_endpoint_mut(ep_id)
            .expect("endpoint exists in staged config");
        if let Some(name) = display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            ep.display_name = name.to_string();
        }
        if let Some(ref url) = validated_url {
            if ep.base_url.as_deref() != Some(url.as_str()) {
                base_url_changed = true;
            }
            ep.base_url = Some(url.clone());
        }
        if let Some(route) = network_route {
            ep.network_route = route;
        }
    }
    if let Some(en) = enabled {
        staged.set_endpoint_enabled(ep_id, en)?;
    } else {
        staged.bump_revision();
    }

    let clean_key = api_key_opt.filter(|s| !s.as_str().trim().is_empty());
    let mut key_ref_written = None;
    let mut key_hint = None;
    if clean_key.is_some() {
        let kref = format!("{ep_id}:slot-primary");
        let ep = staged
            .find_endpoint_mut(ep_id)
            .expect("endpoint exists in staged config");
        if let Some(first) = ep.account_slots.first_mut() {
            first.vault_key_ref = Some(kref.clone());
        } else {
            ep.account_slots.push(AccountSlot {
                slot_id: "slot-primary".to_string(),
                label: "主账号".to_string(),
                config_dir_env: None,
                config_dir_path: None,
                vault_key_ref: Some(kref.clone()),
                status: AccountSlotStatus::Active,
                failure_count: 0,
                last_used_epoch_ms: None,
            });
        }
        ep.logged_in = true;
        key_ref_written = Some(kref);
    }

    staged.validate()?;

    if let (Some(ref kref), Some(ref secret)) = (&key_ref_written, &clean_key) {
        let trimmed = SecretString::new(secret.as_str().trim().to_string());
        let mask = trimmed.mask_hint();
        store.set_secret(kref, &trimmed)?;
        if !mask.is_empty() {
            key_hint = Some(mask);
        }
    }

    let endpoint = staged
        .find_endpoint(ep_id)
        .cloned()
        .expect("edited endpoint exists");
    *cfg = staged;

    Ok(EndpointEditReceipt {
        endpoint,
        key_ref_written,
        key_hint,
        cleared_stale_key_refs: Vec::new(),
        base_url_changed,
    })
}

/// Deletes `endpoint_id` from `cfg` (rotating `primary_endpoint_id` and clearing scenario slots)
/// AND removes all bound `vault.enc` secrets associated with that endpoint's account slots.
pub fn delete_endpoint_with_vault(
    cfg: &mut BrainConfig,
    store: &BrainStore,
    endpoint_id: &str,
) -> Result<BrainEndpoint, BrainError> {
    let removed = cfg.delete_endpoint(endpoint_id)?;
    for slot in &removed.account_slots {
        if let Some(ref kref) = slot.vault_key_ref {
            let _ = store.delete_secret(kref);
        }
    }
    Ok(removed)
}

fn sanitize_profile_dir_segment(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if clean.is_empty() {
        "profile".to_string()
    } else {
        clean
    }
}

/// Adds an isolated multi-account profile slot to `endpoint_id`:
/// - For `CloudApi`: encrypts and stores the required API key in `vault.enc` (`0600`).
/// - For `LocalTool`: allocates an isolated `0700` sandbox/config directory with native
///   `config_dir_env` (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `GEMINI_CLI_HOME`, etc.).
/// - For `ExternalAgent`: attaches an account slot (storing optional token in `vault.enc`).
pub fn add_account_profile(
    cfg: &mut BrainConfig,
    store: &BrainStore,
    endpoint_id: &str,
    label: Option<String>,
    api_key_opt: Option<SecretString>,
    config_dir_override: Option<String>,
) -> Result<AccountSlot, BrainError> {
    let ep_id = endpoint_id.trim();
    if ep_id.is_empty() {
        return Err(BrainError::InvalidArgument(
            "endpoint_id must not be empty".to_string(),
        ));
    }

    let mut staged = cfg.clone();
    let ep_kind = staged
        .find_endpoint(ep_id)
        .ok_or_else(|| BrainError::EndpointNotFound(ep_id.to_string()))?
        .kind;
    let ep_provider = staged
        .find_endpoint(ep_id)
        .expect("endpoint exists")
        .provider
        .clone();

    let next_num = {
        let ep = staged.find_endpoint(ep_id).expect("endpoint exists");
        let mut n = ep.account_slots.len() + 1;
        while ep
            .account_slots
            .iter()
            .any(|s| s.slot_id == format!("slot-profile-{n}"))
        {
            n += 1;
        }
        n
    };
    let slot_id = format!("slot-profile-{next_num}");
    let clean_label = label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("账号 {next_num}"));

    let initial_status = {
        let ep = staged.find_endpoint(ep_id).expect("endpoint exists");
        if ep.account_slots.is_empty() {
            AccountSlotStatus::Active
        } else {
            AccountSlotStatus::Standby
        }
    };

    let clean_key = api_key_opt.filter(|s| !s.as_str().trim().is_empty());
    let mut secret_to_write: Option<(String, SecretString)> = None;
    let mut dir_to_create: Option<PathBuf> = None;

    let slot = match ep_kind {
        BrainKind::CloudApi => {
            let secret = clean_key.ok_or_else(|| {
                BrainError::InvalidArgument(
                    "adding a cloud account profile requires a non-empty api_key".to_string(),
                )
            })?;
            let kref = format!("{ep_id}:{slot_id}");
            secret_to_write = Some((
                kref.clone(),
                SecretString::new(secret.as_str().trim().to_string()),
            ));
            AccountSlot {
                slot_id: slot_id.clone(),
                label: clean_label,
                config_dir_env: None,
                config_dir_path: None,
                vault_key_ref: Some(kref),
                status: initial_status,
                failure_count: 0,
                last_used_epoch_ms: None,
            }
        }
        BrainKind::LocalTool => {
            let env_var = default_config_dir_env(&ep_provider)
                .unwrap_or("SOVEREIGN_PROFILE_DIR")
                .to_string();
            let sandbox_dir = match config_dir_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(custom) => {
                    let p = PathBuf::from(custom);
                    if is_tmp_path(&p) {
                        return Err(BrainError::InsecurePermissions {
                            path: custom.to_string(),
                            mode: 0,
                            owner_uid: 0,
                            expected_uid: crate::store::current_euid(),
                        });
                    }
                    p
                }
                None => store
                    .config_dir()
                    .join("profiles")
                    .join(sanitize_profile_dir_segment(ep_id))
                    .join(&slot_id),
            };
            dir_to_create = Some(sandbox_dir.clone());
            AccountSlot {
                slot_id: slot_id.clone(),
                label: clean_label,
                config_dir_env: Some(env_var),
                config_dir_path: Some(sandbox_dir.display().to_string()),
                vault_key_ref: None,
                status: initial_status,
                failure_count: 0,
                last_used_epoch_ms: None,
            }
        }
        BrainKind::ExternalAgent => {
            let kref = if let Some(secret) = clean_key {
                let k = format!("{ep_id}:{slot_id}");
                secret_to_write = Some((
                    k.clone(),
                    SecretString::new(secret.as_str().trim().to_string()),
                ));
                Some(k)
            } else {
                None
            };
            AccountSlot {
                slot_id: slot_id.clone(),
                label: clean_label,
                config_dir_env: None,
                config_dir_path: None,
                vault_key_ref: kref,
                status: initial_status,
                failure_count: 0,
                last_used_epoch_ms: None,
            }
        }
    };

    {
        let ep = staged.find_endpoint_mut(ep_id).expect("endpoint exists");
        ep.account_slots.push(slot.clone());
        if ep.kind == BrainKind::CloudApi || is_external_assistant_endpoint(ep) {
            ep.logged_in = true;
        }
    }
    staged.bump_revision();
    staged.validate()?;

    if let Some(ref dir) = dir_to_create {
        ensure_dir_0700(dir)?;
    }
    if let Some((ref kref, ref secret)) = secret_to_write {
        store.set_secret(kref, secret)?;
    }

    *cfg = staged;
    Ok(slot)
}

/// Removes an account profile slot from `endpoint_id`, deleting any bound `vault.enc` secret
/// and promoting the next available slot to `Active` if the active slot was removed.
pub fn remove_account_profile(
    cfg: &mut BrainConfig,
    store: &BrainStore,
    endpoint_id: &str,
    slot_id: &str,
) -> Result<AccountSlot, BrainError> {
    let ep = cfg
        .find_endpoint_mut(endpoint_id)
        .ok_or_else(|| BrainError::EndpointNotFound(endpoint_id.to_string()))?;
    let idx = ep
        .account_slots
        .iter()
        .position(|s| s.slot_id == slot_id)
        .ok_or_else(|| {
            BrainError::InvalidArgument(format!(
                "account slot {slot_id:?} not found on endpoint {endpoint_id:?}"
            ))
        })?;
    let removed = ep.account_slots.remove(idx);
    if let Some(ref kref) = removed.vault_key_ref {
        let _ = store.delete_secret(kref);
    }
    let now = epoch_now_ms();
    if !ep
        .account_slots
        .iter()
        .any(|s| matches!(s.status, AccountSlotStatus::Active))
    {
        if let Some(next_avail) = ep.account_slots.iter_mut().find(|s| s.is_available_at(now)) {
            next_avail.status = AccountSlotStatus::Active;
        }
    }
    if ep.kind == BrainKind::CloudApi && !endpoint_has_bound_vault_key(ep) {
        ep.logged_in = false;
    }
    cfg.bump_revision();
    Ok(removed)
}

/// Sorts a slice of [`ModelInfo`] in-place by fastest benchmarked TTFT (available first,
/// lowest `ttft_ms` first, tie-broken by highest `tok_per_sec`, unbenchmarked next, failed last).
pub fn sort_models_by_fastest(models: &mut [ModelInfo]) {
    let status_rank = |b: Option<&ModelBenchmark>| -> u8 {
        match b.map(|m| m.status) {
            Some(ModelBenchmarkStatus::Available) => 0,
            None => 1,
            Some(ModelBenchmarkStatus::RateLimited429) => 2,
            Some(ModelBenchmarkStatus::Timeout) => 3,
            Some(ModelBenchmarkStatus::Deprecated404) => 4,
            Some(ModelBenchmarkStatus::Unauthorized) => 5,
            Some(ModelBenchmarkStatus::Unreachable) => 6,
        }
    };
    models.sort_by(|a, b| {
        status_rank(a.benchmark.as_ref())
            .cmp(&status_rank(b.benchmark.as_ref()))
            .then_with(|| {
                let ta = a
                    .benchmark
                    .as_ref()
                    .and_then(|x| x.ttft_ms)
                    .unwrap_or(f64::INFINITY);
                let tb = b
                    .benchmark
                    .as_ref()
                    .and_then(|x| x.ttft_ms)
                    .unwrap_or(f64::INFINITY);
                ta.total_cmp(&tb)
            })
            .then_with(|| {
                let tps_a = a
                    .benchmark
                    .as_ref()
                    .and_then(|x| x.tok_per_sec)
                    .unwrap_or(0.0);
                let tps_b = b
                    .benchmark
                    .as_ref()
                    .and_then(|x| x.tok_per_sec)
                    .unwrap_or(0.0);
                tps_b.total_cmp(&tps_a)
            })
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Applies selective benchmark results onto `ep.models` (marking 404 models deprecated with
/// replacement hints) and optionally reorders `ep.models` fastest-first.
pub fn apply_benchmarks_to_endpoint(
    ep: &mut BrainEndpoint,
    results: &[ModelBenchResult],
    sort_fastest: bool,
) {
    for r in results {
        if let Some(m) = ep.models.iter_mut().find(|m| m.id == r.model_id) {
            m.benchmark = Some(r.benchmark.clone());
            if r.benchmark.status == ModelBenchmarkStatus::Deprecated404 {
                m.deprecated = true;
                if r.suggested_replacement.is_some() {
                    m.suggested_replacement = r.suggested_replacement.clone();
                }
            }
        }
    }
    if sort_fastest {
        sort_models_by_fastest(&mut ep.models);
    }
}

/// Returns `true` if `url` is a strictly loopback HTTP/HTTPS endpoint (`127.0.0.1`, `[::1]`, `localhost`).
pub fn is_loopback_url(url: &str) -> bool {
    let trimmed = url.trim();
    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = if let Some(after_open) = authority.strip_prefix('[') {
        let Some(end) = after_open.find(']') else {
            return false;
        };
        let ip_part = &after_open[..end];
        let tail = &after_open[end + 1..];
        if !tail.is_empty() && !tail.starts_with(':') {
            return false;
        }
        ip_part
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Strictly validates a model identifier (`[A-Za-z0-9._:-]`, 1..=128 ASCII chars, no `..`).
/// Prevents URL path/query injection when constructing provider endpoints.
pub fn validate_model_name(model_name: &str) -> Result<String, BrainError> {
    let trimmed = model_name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(BrainError::InvalidArgument(format!(
            "model_name must be 1..=128 ASCII characters, got len={}",
            trimmed.len()
        )));
    }
    if trimmed.contains("..") {
        return Err(BrainError::InvalidArgument(
            "model_name must not contain '..' path traversal sequence".to_string(),
        ));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
    {
        return Err(BrainError::InvalidArgument(format!(
            "model_name contains forbidden characters (allowed: [A-Za-z0-9._:-]): {trimmed:?}"
        )));
    }
    Ok(trimmed.to_string())
}

/// Automatically infers atomic capabilities for a `(provider, model_id)` pair.
pub fn infer_model_capabilities(provider: &str, model_id: &str) -> Vec<Capability> {
    let p = provider.trim().to_ascii_lowercase();
    let m = model_id.trim().to_ascii_lowercase();
    let mut caps = Vec::new();

    let is_local = matches!(
        p.as_str(),
        "ollama" | "lmstudio" | "mlx" | "mlx-local" | "omlx" | "apple" | "local-sovereign"
    );
    if is_local {
        caps.push(Capability::Local);
    }

    // Specialized non-chat families first
    let is_embed = m.contains("embed") || m.contains("bge-") || m.contains("e5-");
    let is_media = m.contains("imagen")
        || m.contains("dall-e")
        || m.contains("gpt-image")
        || m.contains("veo")
        || m.contains("sora")
        || m.contains("flux")
        || m.contains("sdxl")
        || m.contains("seedream")
        || m.contains("wanx");
    let is_speech_only = m.contains("whisper")
        || m.contains("tts")
        || m.contains("transcribe")
        || m.contains("cosyvoice")
        || m.contains("sensevoice");

    if is_embed {
        caps.push(Capability::Embed);
        return caps;
    }
    if is_media {
        caps.push(Capability::MediaGen);
        return caps;
    }
    if is_speech_only {
        caps.push(Capability::Speech);
        return caps;
    }

    // General conversational/reasoning models
    caps.push(Capability::Chat);

    // Fast/lightweight tier
    if m.contains("flash")
        || m.contains("mini")
        || m.contains("nano")
        || m.contains("haiku")
        || m.contains("turbo")
        || m.contains("lite")
        || m.contains("fast")
        || m.contains("air")
        || m.contains("small")
        || m.contains(":0.5b")
        || m.contains(":1b")
        || m.contains(":1.5b")
        || m.contains(":3b")
        || m.contains(":4b")
        || m.contains(":7b")
        || m.contains(":8b")
        || m.contains("-3b")
        || m.contains("-7b")
        || m.contains("-8b")
    {
        caps.push(Capability::Fast);
    }

    // Realtime full-duplex audio/video
    if m.contains("realtime") || m.contains("live") || m.contains("omni") || m.contains("rtc") {
        caps.push(Capability::Realtime);
        caps.push(Capability::Speech);
    }

    // Vision / OCR / GUI grounding
    if m.contains("vision")
        || m.contains("-vl")
        || m.contains("vl-")
        || m.contains("vl:")
        || m.contains("omni")
        || m.contains("ui-tars")
        || m.contains("dexter")
        || m.contains("qvq")
        || m.contains("gpt-4o")
        || m.contains("gpt-4.1")
        || m.contains("gpt-5")
        || m.contains("gemini-2")
        || m.contains("gemini-1.5")
        || m.contains("gemini-3")
        || m.contains("gemini-4")
        || m.contains("claude-3-5")
        || m.contains("claude-3-7")
        || m.contains("claude-sonnet-4")
        || m.contains("claude-opus-4")
        || m.contains("claude-haiku-4")
        || m.contains("llava")
        || m.contains("minicpm-v")
    {
        caps.push(Capability::VisionGui);
    }

    // Audio/Speech multimodal models
    if (m.contains("audio")
        || m.contains("speech")
        || m.contains("gemini-2")
        || m.contains("gemini-4"))
        && !caps.contains(&Capability::Speech)
    {
        caps.push(Capability::Speech);
    }

    caps
}

/// Automatically infers whether a model supports configurable reasoning/thinking depth.
pub fn infer_supports_reasoning(provider: &str, model_id: &str) -> bool {
    let p = provider.trim().to_ascii_lowercase();
    let m = model_id.trim().to_ascii_lowercase();
    if matches!(
        p.as_str(),
        "agy" | "claude" | "codex" | "gemini" | "opencode"
    ) && m.is_empty()
    {
        return true;
    }
    m.starts_with("o1")
        || m.starts_with("o3")
        || m.starts_with("o4")
        || m.contains("gpt-5")
        || m.contains("gemini-2.5")
        || m.contains("gemini-3")
        || m.contains("gemini-4")
        || m.contains("thinking")
        || m.contains("reasoner")
        || m.contains("deepseek-r1")
        || m.contains("qwq")
        || m.contains("qwen3")
        || m.contains("claude-3-7")
        || m.contains("claude-sonnet-4")
        || m.contains("claude-opus-4")
        || m.contains("seed-thinking")
        || m.contains("r1")
}

/// Parses OpenAI-compatible `/v1/models` JSON into [`ModelInfo`] entries.
pub fn parse_openai_models_json(
    provider: &str,
    raw_json: &str,
) -> Result<Vec<ModelInfo>, BrainError> {
    let val: Value = serde_json::from_str(raw_json.trim())?;
    let arr = val
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| val.as_array())
        .ok_or_else(|| BrainError::UpstreamError {
            reason: "missing 'data' array in /v1/models response".to_string(),
        })?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(raw_id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let clean_id = raw_id.trim();
        if clean_id.is_empty() {
            continue;
        }
        // Only keep safe model IDs (skip weird malformed entries without aborting the whole list).
        if validate_model_name(clean_id).is_err() {
            continue;
        }
        let display_name = item
            .get("display_name")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(clean_id)
            .to_string();
        let deprecated = item
            .get("deprecated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.push(ModelInfo {
            id: clean_id.to_string(),
            display_name,
            capabilities: infer_model_capabilities(provider, clean_id),
            supports_reasoning: infer_supports_reasoning(provider, clean_id),
            deprecated,
            suggested_replacement: None,
            benchmark: None,
        });
    }
    Ok(out)
}

/// Parses Google Gemini `/v1beta/models` JSON into [`ModelInfo`] entries.
pub fn parse_gemini_models_json(raw_json: &str) -> Result<Vec<ModelInfo>, BrainError> {
    let val: Value = serde_json::from_str(raw_json.trim())?;
    let arr =
        val.get("models")
            .and_then(Value::as_array)
            .ok_or_else(|| BrainError::UpstreamError {
                reason: "missing 'models' array in Gemini /v1beta/models response".to_string(),
            })?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(raw_name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let stripped = raw_name
            .trim()
            .strip_prefix("models/")
            .unwrap_or(raw_name.trim());
        if validate_model_name(stripped).is_err() {
            continue;
        }
        let display_name = item
            .get("displayName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(stripped)
            .to_string();
        let mut caps = infer_model_capabilities("gemini", stripped);
        if let Some(methods) = item
            .get("supportedGenerationMethods")
            .and_then(Value::as_array)
        {
            let has_bidi = methods
                .iter()
                .filter_map(Value::as_str)
                .any(|m| m.eq_ignore_ascii_case("bidiGenerateContent"));
            if has_bidi && !caps.contains(&Capability::Realtime) {
                caps.push(Capability::Realtime);
            }
            let has_embed = methods
                .iter()
                .filter_map(Value::as_str)
                .any(|m| m.eq_ignore_ascii_case("embedContent"));
            if has_embed && !caps.contains(&Capability::Embed) {
                caps.push(Capability::Embed);
            }
        }
        let supports_reasoning = item
            .get("thinking")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| infer_supports_reasoning("gemini", stripped));
        out.push(ModelInfo {
            id: stripped.to_string(),
            display_name,
            capabilities: caps,
            supports_reasoning,
            deprecated: false,
            suggested_replacement: None,
            benchmark: None,
        });
    }
    Ok(out)
}

/// Parses Anthropic `/v1/models` JSON into [`ModelInfo`] entries.
pub fn parse_anthropic_models_json(raw_json: &str) -> Result<Vec<ModelInfo>, BrainError> {
    parse_openai_models_json("anthropic", raw_json)
}

/// Detects whether `selected_model_id` is absent/deprecated relative to `available_models` and
/// returns a same-family replacement model suggestion.
pub fn detect_deprecated_and_suggest(
    provider: &str,
    selected_model_id: &str,
    available_models: &[ModelInfo],
) -> Option<String> {
    let sel = selected_model_id.trim();
    if sel.is_empty() {
        return None;
    }
    if let Some(found) = available_models.iter().find(|m| m.id == sel) {
        if !found.deprecated {
            return None;
        }
    }

    let sel_lower = sel.to_ascii_lowercase();
    // Extract family prefix (e.g. "gemini", "gpt-4o", "claude-sonnet", "qwen", "deepseek", "doubao").
    let family_keywords: Vec<&str> = if sel_lower.contains("flash") {
        vec!["flash", "gemini-2.5", "gemini"]
    } else if sel_lower.contains("gemini") {
        vec!["gemini-2.5-pro", "gemini-2.5-flash", "gemini-2", "gemini"]
    } else if sel_lower.contains("mini") {
        vec!["mini", "gpt-4o", "gpt-4"]
    } else if sel_lower.contains("gpt") {
        vec!["gpt-4.1", "gpt-4o", "gpt-5", "gpt"]
    } else if sel_lower.contains("sonnet") {
        vec!["claude-sonnet-4", "sonnet", "claude"]
    } else if sel_lower.contains("opus") {
        vec!["claude-opus-4", "claude-sonnet-4", "claude"]
    } else if sel_lower.contains("haiku") {
        vec!["haiku", "claude"]
    } else if sel_lower.contains("claude") {
        vec!["claude-sonnet-4", "claude"]
    } else if sel_lower.contains("deepseek") {
        vec!["deepseek-chat", "deepseek-reasoner", "deepseek"]
    } else if sel_lower.contains("qwen") {
        vec!["qwen-plus", "qwen-max", "qwen"]
    } else if sel_lower.contains("doubao") {
        vec!["doubao-1-5-pro", "doubao"]
    } else {
        vec![]
    };

    for kw in family_keywords {
        if let Some(cand) = available_models
            .iter()
            .find(|m| !m.deprecated && m.id != sel && m.id.to_ascii_lowercase().contains(kw))
        {
            return Some(cand.id.clone());
        }
    }

    if let Some(first_active) = available_models
        .iter()
        .find(|m| !m.deprecated && m.id != sel)
    {
        return Some(first_active.id.clone());
    }

    find_cloud_preset(provider)
        .map(|p| p.default_model)
        .filter(|d| !d.is_empty() && d != sel)
}

/// Sanitizes an upstream error snippet, stripping exact secret literals and running `Redactor`.
pub fn sanitize_upstream_error(raw: &str, secret: Option<&SecretString>) -> String {
    let mut scrubbed = raw.to_string();
    if let Some(sec) = secret {
        let lit = sec.as_str();
        if !lit.is_empty() {
            scrubbed = scrubbed.replace(lit, "[REDACTED]");
        }
    }
    let redacted = Redactor::new().redact_str(&scrubbed);
    let collapsed: String = redacted
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = collapsed.trim();
    if trimmed.chars().count() > MAX_ERROR_SNIPPET_CHARS {
        let prefix: String = trimmed.chars().take(MAX_ERROR_SNIPPET_CHARS - 1).collect();
        format!("{prefix}…")
    } else {
        trimmed.to_string()
    }
}

fn escape_curl_value(raw: &str) -> Result<String, BrainError> {
    if raw.chars().any(|c| c == '\r' || c == '\n' || c == '\0') {
        return Err(BrainError::InvalidArgument(
            "curl config value contains forbidden newline or NUL byte".to_string(),
        ));
    }
    let mut out = String::with_capacity(raw.len() + 4);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Drop guard that securely removes temporary `0600` request body files.
struct EphemeralRequestFile {
    path: PathBuf,
}

impl EphemeralRequestFile {
    fn create(body_bytes: &[u8]) -> Result<Self, BrainError> {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let base_dir = resolve_sovereign_config_dir()
            .map(|d| d.join("tmp"))
            .unwrap_or_else(|_| std::env::temp_dir().join("sovereign-brain-tmp"));
        ensure_dir_0700(&base_dir)?;
        let path = base_dir.join(format!("req-{}-{seq}.json", std::process::id()));
        write_atomic_0600(&path, body_bytes)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for EphemeralRequestFile {
    fn drop(&mut self) {
        let _ = fs::write(&self.path, b"");
        let _ = fs::remove_file(&self.path);
    }
}

/// Result of `fetch_provider_models`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchModelsResult {
    pub endpoint_id: String,
    pub provider: String,
    pub models: Vec<ModelInfo>,
    pub deprecated_selected_model: Option<String>,
    pub suggested_replacement: Option<String>,
}

/// Single selective model benchmark result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelBenchResult {
    pub model_id: String,
    pub benchmark: ModelBenchmark,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_replacement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_redacted: Option<String>,
}

/// Pure-stdlib + `/usr/bin/curl -K -` cloud client (zero heavy HTTP/TLS crates, zero argv secrets).
#[derive(Debug, Clone)]
pub struct CloudClient {
    curl_bin: PathBuf,
    connect_timeout_secs: u64,
    max_time_secs: u64,
    allow_loopback_http_for_tests: bool,
}

impl Default for CloudClient {
    fn default() -> Self {
        Self {
            curl_bin: PathBuf::from("/usr/bin/curl"),
            connect_timeout_secs: 8,
            max_time_secs: 20,
            allow_loopback_http_for_tests: false,
        }
    }
}

impl CloudClient {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_timeouts(mut self, connect_secs: u64, max_secs: u64) -> Self {
        self.connect_timeout_secs = connect_secs.max(1);
        self.max_time_secs = max_secs.max(2);
        self
    }

    /// Enables loopback-only `http://127.0.0.1` endpoints strictly for local mock tests
    /// (non-loopback plaintext `http://` remains hard-rejected!).
    pub fn with_loopback_http_allowed(mut self, allow: bool) -> Self {
        self.allow_loopback_http_for_tests = allow;
        self
    }

    fn validate_url_for_client(&self, url: &str, kind: BrainKind) -> Result<String, BrainError> {
        let trimmed = url.trim().trim_end_matches('/');
        if kind == BrainKind::LocalTool {
            if !is_loopback_url(trimmed) {
                return Err(BrainError::LocalOnlyEgressForbidden {
                    reason: format!("local endpoint must be loopback, got {trimmed:?}"),
                });
            }
            return Ok(trimmed.to_string());
        }
        if self.allow_loopback_http_for_tests && is_loopback_url(trimmed) {
            return Ok(trimmed.to_string());
        }
        validate_cloud_base_url(trimmed)
    }

    /// Fetches all available models for `endpoint` using official `/v1/models` or `/v1beta/models`.
    pub fn fetch_provider_models(
        &self,
        endpoint: &BrainEndpoint,
        secret: &SecretString,
    ) -> Result<FetchModelsResult, BrainError> {
        let raw_base = endpoint
            .base_url
            .as_deref()
            .ok_or_else(|| BrainError::InvalidArgument("endpoint missing base_url".to_string()))?;
        let base = self.validate_url_for_client(raw_base, endpoint.kind)?;
        let protocol = protocol_for_provider(&endpoint.provider);
        let url = format!("{base}/models");

        let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
        match protocol {
            CloudProtocol::GeminiNative => {
                headers.push(("x-goog-api-key".to_string(), secret.as_str().to_string()));
            }
            CloudProtocol::AnthropicNative => {
                headers.push(("x-api-key".to_string(), secret.as_str().to_string()));
                headers.push(("anthropic-version".to_string(), "2023-06-01".to_string()));
            }
            CloudProtocol::OpenAiCompat => {
                headers.push((
                    "Authorization".to_string(),
                    format!("Bearer {}", secret.as_str()),
                ));
            }
        }

        let resp = self.exec_curl("GET", &url, &headers, None, Some(secret))?;
        if !(200..300).contains(&resp.http_code) {
            let snippet = sanitize_upstream_error(&resp.body, Some(secret));
            return Err(BrainError::UpstreamError {
                reason: format!("HTTP {} fetching models: {snippet}", resp.http_code),
            });
        }

        let models = match protocol {
            CloudProtocol::GeminiNative => parse_gemini_models_json(&resp.body)?,
            CloudProtocol::AnthropicNative => parse_anthropic_models_json(&resp.body)?,
            CloudProtocol::OpenAiCompat => {
                parse_openai_models_json(&endpoint.provider, &resp.body)?
            }
        };

        let (deprecated_selected_model, suggested_replacement) = if let Some(ref sel) =
            endpoint.selected_model_id
        {
            if let Some(repl) = detect_deprecated_and_suggest(&endpoint.provider, sel, &models) {
                (Some(sel.clone()), Some(repl))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        Ok(FetchModelsResult {
            endpoint_id: endpoint.id.clone(),
            provider: endpoint.provider.clone(),
            models,
            deprecated_selected_model,
            suggested_replacement,
        })
    }

    /// Calls official `/v1/models` or Gemini `/v1beta/models` and optionally falls back to
    /// [`curated_cloud_models`] if the upstream list is empty or transiently unreachable
    /// (preserving hard errors on 401/403 authentication failures).
    pub fn fetch_cloud_models(
        &self,
        endpoint: &BrainEndpoint,
        secret: &SecretString,
        fallback_to_curated: bool,
    ) -> Result<FetchModelsResult, BrainError> {
        match self.fetch_provider_models(endpoint, secret) {
            Ok(mut res) => {
                if res.models.is_empty() && fallback_to_curated {
                    res.models = curated_cloud_models(&endpoint.provider);
                }
                Ok(res)
            }
            Err(BrainError::UpstreamError { reason })
                if fallback_to_curated
                    && !reason.contains("HTTP 401")
                    && !reason.contains("HTTP 403") =>
            {
                let models = curated_cloud_models(&endpoint.provider);
                let (deprecated_selected_model, suggested_replacement) =
                    if let Some(ref sel) = endpoint.selected_model_id {
                        if let Some(repl) =
                            detect_deprecated_and_suggest(&endpoint.provider, sel, &models)
                        {
                            (Some(sel.clone()), Some(repl))
                        } else {
                            (None, None)
                        }
                    } else {
                        (None, None)
                    };
                Ok(FetchModelsResult {
                    endpoint_id: endpoint.id.clone(),
                    provider: endpoint.provider.clone(),
                    models,
                    deprecated_selected_model,
                    suggested_replacement,
                })
            }
            Err(e) => Err(e),
        }
    }

    /// Selective speed probe returning `status` (`available|rate_limited_429|unauthorized|timeout|deprecated_404|unreachable`),
    /// `ttft_ms`, and `tok_per_sec`, sorted fastest-first (convenience wrapper over [`CloudClient::benchmark_selected_models`]).
    pub fn probe_model_speed(
        &self,
        endpoint: &BrainEndpoint,
        secret: Option<&SecretString>,
        model_ids: &[String],
    ) -> Result<Vec<ModelBenchResult>, BrainError> {
        self.benchmark_selected_models(endpoint, secret, model_ids)
    }

    /// Selectively benchmarks ONLY the explicitly specified `model_ids` (never blindly testing all
    /// 100 models!), measuring real connectivity status, TTFT (ms), and tok/s, sorted fastest-first!
    pub fn benchmark_selected_models(
        &self,
        endpoint: &BrainEndpoint,
        secret: Option<&SecretString>,
        model_ids: &[String],
    ) -> Result<Vec<ModelBenchResult>, BrainError> {
        if model_ids.is_empty() {
            return Err(BrainError::InvalidArgument(
                "benchmark_selected_models requires at least one explicit model_id".to_string(),
            ));
        }
        if model_ids.len() > MAX_SELECTIVE_BENCH_MODELS {
            return Err(BrainError::InvalidArgument(format!(
                "selective benchmark capped at {MAX_SELECTIVE_BENCH_MODELS} models per call to avoid burning credits (got {})",
                model_ids.len()
            )));
        }

        let raw_base = endpoint
            .base_url
            .as_deref()
            .ok_or_else(|| BrainError::InvalidArgument("endpoint missing base_url".to_string()))?;
        let base = self.validate_url_for_client(raw_base, endpoint.kind)?;
        let protocol = protocol_for_provider(&endpoint.provider);

        let mut results = Vec::with_capacity(model_ids.len());
        for raw_id in model_ids {
            let model_id = validate_model_name(raw_id)?;
            let res = self.probe_single_model(endpoint, &base, protocol, secret, &model_id);
            results.push(res);
        }

        // Sort Available + fastest TTFT first, unavailable at bottom.
        results.sort_unstable_by(|a, b| {
            let rank = |s: ModelBenchmarkStatus| match s {
                ModelBenchmarkStatus::Available => 0u8,
                ModelBenchmarkStatus::RateLimited429 => 1,
                ModelBenchmarkStatus::Timeout => 2,
                ModelBenchmarkStatus::Deprecated404 => 3,
                ModelBenchmarkStatus::Unauthorized => 4,
                ModelBenchmarkStatus::Unreachable => 5,
            };
            rank(a.benchmark.status)
                .cmp(&rank(b.benchmark.status))
                .then_with(|| {
                    let ta = a.benchmark.ttft_ms.unwrap_or(f64::INFINITY);
                    let tb = b.benchmark.ttft_ms.unwrap_or(f64::INFINITY);
                    ta.total_cmp(&tb)
                })
        });

        Ok(results)
    }

    fn probe_single_model(
        &self,
        endpoint: &BrainEndpoint,
        base: &str,
        protocol: CloudProtocol,
        secret: Option<&SecretString>,
        model_id: &str,
    ) -> ModelBenchResult {
        let now = epoch_now_ms();
        let (url, headers, body) = match protocol {
            CloudProtocol::GeminiNative => {
                let url = format!("{base}/models/{model_id}:generateContent");
                let mut h = vec![("Content-Type".to_string(), "application/json".to_string())];
                if let Some(sec) = secret {
                    h.push(("x-goog-api-key".to_string(), sec.as_str().to_string()));
                }
                let body = json!({
                    "contents": [{ "role": "user", "parts": [{ "text": "Reply with OK." }] }],
                    "generationConfig": { "maxOutputTokens": 8, "temperature": 0.0 }
                });
                (url, h, body)
            }
            CloudProtocol::AnthropicNative => {
                let url = format!("{base}/messages");
                let mut h = vec![
                    ("Content-Type".to_string(), "application/json".to_string()),
                    ("anthropic-version".to_string(), "2023-06-01".to_string()),
                ];
                if let Some(sec) = secret {
                    h.push(("x-api-key".to_string(), sec.as_str().to_string()));
                }
                let body = json!({
                    "model": model_id,
                    "max_tokens": 8,
                    "messages": [{ "role": "user", "content": "Reply with OK." }]
                });
                (url, h, body)
            }
            CloudProtocol::OpenAiCompat => {
                let url = if base.ends_with("/chat/completions") {
                    base.to_string()
                } else {
                    format!("{base}/chat/completions")
                };
                let mut h = vec![("Content-Type".to_string(), "application/json".to_string())];
                if let Some(sec) = secret {
                    h.push((
                        "Authorization".to_string(),
                        format!("Bearer {}", sec.as_str()),
                    ));
                }
                let body = json!({
                    "model": model_id,
                    "max_tokens": 8,
                    "temperature": 0.0,
                    "messages": [{ "role": "user", "content": "Reply with OK." }]
                });
                (url, h, body)
            }
        };

        let body_str = serde_json::to_string(&body).unwrap_or_else(|_| "{}".to_string());
        match self.exec_curl("POST", &url, &headers, Some(body_str.as_bytes()), secret) {
            Ok(resp) => {
                let ttft_ms = (resp.time_starttransfer_secs * 1000.0).max(0.1);
                let total_ms = (resp.time_total_secs * 1000.0).max(ttft_ms);
                match resp.http_code {
                    200..=299 => {
                        let out_tokens = estimate_output_tokens(protocol, &resp.body).max(1.0);
                        let gen_secs = ((total_ms - ttft_ms) / 1000.0)
                            .max(resp.time_total_secs)
                            .max(0.001);
                        let tok_per_sec = (out_tokens / gen_secs).min(10_000.0);
                        ModelBenchResult {
                            model_id: model_id.to_string(),
                            benchmark: ModelBenchmark {
                                status: ModelBenchmarkStatus::Available,
                                ttft_ms: Some((ttft_ms * 10.0).round() / 10.0),
                                tok_per_sec: Some((tok_per_sec * 10.0).round() / 10.0),
                                tested_at_epoch_ms: now,
                            },
                            retry_after_secs: None,
                            suggested_replacement: None,
                            error_redacted: None,
                        }
                    }
                    429 => {
                        let retry_after = crate::failover::parse_retry_after_secs(&resp.body);
                        ModelBenchResult {
                            model_id: model_id.to_string(),
                            benchmark: ModelBenchmark {
                                status: ModelBenchmarkStatus::RateLimited429,
                                ttft_ms: Some((ttft_ms * 10.0).round() / 10.0),
                                tok_per_sec: None,
                                tested_at_epoch_ms: now,
                            },
                            retry_after_secs: retry_after,
                            suggested_replacement: None,
                            error_redacted: Some(sanitize_upstream_error(&resp.body, secret)),
                        }
                    }
                    401 | 403 => ModelBenchResult {
                        model_id: model_id.to_string(),
                        benchmark: ModelBenchmark {
                            status: ModelBenchmarkStatus::Unauthorized,
                            ttft_ms: None,
                            tok_per_sec: None,
                            tested_at_epoch_ms: now,
                        },
                        retry_after_secs: None,
                        suggested_replacement: None,
                        error_redacted: Some(sanitize_upstream_error(&resp.body, secret)),
                    },
                    404 => {
                        let repl = detect_deprecated_and_suggest(
                            &endpoint.provider,
                            model_id,
                            &endpoint.models,
                        );
                        ModelBenchResult {
                            model_id: model_id.to_string(),
                            benchmark: ModelBenchmark {
                                status: ModelBenchmarkStatus::Deprecated404,
                                ttft_ms: None,
                                tok_per_sec: None,
                                tested_at_epoch_ms: now,
                            },
                            retry_after_secs: None,
                            suggested_replacement: repl,
                            error_redacted: Some(sanitize_upstream_error(&resp.body, secret)),
                        }
                    }
                    _ => ModelBenchResult {
                        model_id: model_id.to_string(),
                        benchmark: ModelBenchmark {
                            status: ModelBenchmarkStatus::Unreachable,
                            ttft_ms: None,
                            tok_per_sec: None,
                            tested_at_epoch_ms: now,
                        },
                        retry_after_secs: None,
                        suggested_replacement: None,
                        error_redacted: Some(format!(
                            "HTTP {}: {}",
                            resp.http_code,
                            sanitize_upstream_error(&resp.body, secret)
                        )),
                    },
                }
            }
            Err(err) => {
                let msg = err.to_string();
                let status =
                    if msg.contains("exit=28") || msg.to_ascii_lowercase().contains("timed out") {
                        ModelBenchmarkStatus::Timeout
                    } else {
                        ModelBenchmarkStatus::Unreachable
                    };
                ModelBenchResult {
                    model_id: model_id.to_string(),
                    benchmark: ModelBenchmark {
                        status,
                        ttft_ms: None,
                        tok_per_sec: None,
                        tested_at_epoch_ms: now,
                    },
                    retry_after_secs: None,
                    suggested_replacement: None,
                    error_redacted: Some(sanitize_upstream_error(&msg, secret)),
                }
            }
        }
    }

    /// Runs a real chat completion call against a resolved cloud/local-loopback endpoint,
    /// merging optional provider-normalized `ReasoningEffort` params cleanly.
    #[allow(clippy::too_many_arguments)]
    pub fn complete_chat(
        &self,
        endpoint: &BrainEndpoint,
        model_id: &str,
        secret: Option<&SecretString>,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: u32,
        reasoning_params: Option<&ProviderReasoningParams>,
    ) -> Result<(String, u64), BrainError> {
        let clean_model = validate_model_name(model_id)?;
        let raw_base = endpoint
            .base_url
            .as_deref()
            .ok_or_else(|| BrainError::InvalidArgument("endpoint missing base_url".to_string()))?;
        let base = self.validate_url_for_client(raw_base, endpoint.kind)?;
        let protocol = protocol_for_provider(&endpoint.provider);

        let (url, headers, mut body) = match protocol {
            CloudProtocol::GeminiNative => {
                let url = format!("{base}/models/{clean_model}:generateContent");
                let mut h = vec![("Content-Type".to_string(), "application/json".to_string())];
                if let Some(sec) = secret {
                    h.push(("x-goog-api-key".to_string(), sec.as_str().to_string()));
                }
                let mut gen_cfg = json!({
                    "temperature": 0.2,
                    "maxOutputTokens": max_tokens.clamp(16, 4096)
                });
                if let Some(rp) = reasoning_params {
                    if let Some(tc) = rp.api_params.get("thinkingConfig") {
                        gen_cfg["thinkingConfig"] = tc.clone();
                    }
                }
                let body = json!({
                    "system_instruction": { "parts": [{ "text": system_prompt }] },
                    "contents": [{ "role": "user", "parts": [{ "text": user_prompt }] }],
                    "generationConfig": gen_cfg
                });
                (url, h, body)
            }
            CloudProtocol::AnthropicNative => {
                let url = format!("{base}/messages");
                let mut h = vec![
                    ("Content-Type".to_string(), "application/json".to_string()),
                    ("anthropic-version".to_string(), "2023-06-01".to_string()),
                ];
                if let Some(sec) = secret {
                    h.push(("x-api-key".to_string(), sec.as_str().to_string()));
                }
                let mut body = json!({
                    "model": clean_model,
                    "system": system_prompt,
                    "max_tokens": max_tokens.clamp(16, 4096),
                    "messages": [{ "role": "user", "content": user_prompt }]
                });
                if let Some(rp) = reasoning_params {
                    if let Some(t) = rp.api_params.get("thinking") {
                        body["thinking"] = t.clone();
                    }
                }
                (url, h, body)
            }
            CloudProtocol::OpenAiCompat => {
                let url = if base.ends_with("/chat/completions") {
                    base
                } else {
                    format!("{base}/chat/completions")
                };
                let mut h = vec![("Content-Type".to_string(), "application/json".to_string())];
                if let Some(sec) = secret {
                    h.push((
                        "Authorization".to_string(),
                        format!("Bearer {}", sec.as_str()),
                    ));
                }
                let mut body = json!({
                    "model": clean_model,
                    "temperature": 0.2,
                    "max_tokens": max_tokens.clamp(16, 4096),
                    "messages": [
                        { "role": "system", "content": system_prompt },
                        { "role": "user", "content": user_prompt }
                    ]
                });
                if let Some(rp) = reasoning_params {
                    if let (Some(dst), Some(src)) =
                        (body.as_object_mut(), rp.api_params.as_object())
                    {
                        for (k, v) in src {
                            dst.insert(k.clone(), v.clone());
                        }
                    }
                }
                (url, h, body)
            }
        };

        let _ = &mut body;
        let payload = serde_json::to_string(&body)?;
        let resp = self.exec_curl("POST", &url, &headers, Some(payload.as_bytes()), secret)?;
        if !(200..300).contains(&resp.http_code) {
            let snippet = sanitize_upstream_error(&resp.body, secret);
            return Err(BrainError::UpstreamError {
                reason: format!("HTTP {}: {snippet}", resp.http_code),
            });
        }
        let text = extract_chat_text(protocol, &resp.body)?;
        let tokens = estimate_output_tokens(protocol, &resp.body).round() as u64;
        Ok((text, tokens))
    }

    fn exec_curl(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body_bytes: Option<&[u8]>,
        secret_for_redaction: Option<&SecretString>,
    ) -> Result<CurlRawResponse, BrainError> {
        let mut cfg_lines = String::with_capacity(256);
        cfg_lines.push_str(&format!("url = \"{}\"\n", escape_curl_value(url)?));
        cfg_lines.push_str(&format!("request = \"{}\"\n", escape_curl_value(method)?));
        for (k, v) in headers {
            cfg_lines.push_str(&format!(
                "header = \"{}: {}\"\n",
                escape_curl_value(k)?,
                escape_curl_value(v)?
            ));
        }
        let cfg_secret = SecretString::new(cfg_lines);

        let body_file = match body_bytes {
            Some(bytes) => Some(EphemeralRequestFile::create(bytes)?),
            None => None,
        };

        let mut cmd = Command::new(&self.curl_bin);
        cmd.arg("-sS")
            .arg("--connect-timeout")
            .arg(self.connect_timeout_secs.to_string())
            .arg("--max-time")
            .arg(self.max_time_secs.to_string())
            .arg("-w")
            .arg("\n__SV_META__:%{http_code}:%{time_starttransfer}:%{time_total}");
        if let Some(ref f) = body_file {
            cmd.arg("--data-binary")
                .arg(format!("@{}", f.path().display()));
        }
        cmd.arg("-K")
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(cfg_secret.as_bytes())?;
            let _ = stdin.flush();
        }
        drop(cfg_secret);

        let mut stdout_buf = Vec::with_capacity(4096);
        if let Some(stdout) = child.stdout.take() {
            stdout
                .take((MAX_HTTP_RESPONSE_BYTES + 1) as u64)
                .read_to_end(&mut stdout_buf)?;
        }
        let mut stderr_buf = Vec::new();
        if let Some(stderr) = child.stderr.take() {
            stderr.take(8192).read_to_end(&mut stderr_buf)?;
        }

        let status = child.wait()?;
        if !status.success() {
            let code_num = status.code().unwrap_or(-1);
            let err_raw = String::from_utf8_lossy(&stderr_buf);
            let clean = sanitize_upstream_error(&err_raw, secret_for_redaction);
            return Err(BrainError::UpstreamError {
                reason: format!("curl failed (exit={code_num}): {clean}"),
            });
        }
        if stdout_buf.len() > MAX_HTTP_RESPONSE_BYTES {
            return Err(BrainError::UpstreamError {
                reason: "upstream HTTP response exceeded 1 MiB safety limit".to_string(),
            });
        }

        let full = String::from_utf8_lossy(&stdout_buf);
        parse_curl_meta_output(&full)
    }
}

struct CurlRawResponse {
    body: String,
    http_code: u16,
    time_starttransfer_secs: f64,
    time_total_secs: f64,
}

fn parse_curl_meta_output(raw: &str) -> Result<CurlRawResponse, BrainError> {
    const MARKER: &str = "\n__SV_META__:";
    let Some(idx) = raw.rfind(MARKER) else {
        return Err(BrainError::UpstreamError {
            reason: "missing curl metadata marker".to_string(),
        });
    };
    let body = raw[..idx].to_string();
    let tail = raw[idx + MARKER.len()..].trim();
    let mut parts = tail.split(':');
    let http_code = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| BrainError::UpstreamError {
            reason: format!("invalid curl HTTP code in marker: {tail:?}"),
        })?;
    let ttft_s = parts
        .next()
        .and_then(|s| s.replace(',', ".").parse::<f64>().ok())
        .unwrap_or(0.0);
    let total_s = parts
        .next()
        .and_then(|s| s.replace(',', ".").parse::<f64>().ok())
        .unwrap_or(ttft_s);
    Ok(CurlRawResponse {
        body,
        http_code,
        time_starttransfer_secs: ttft_s,
        time_total_secs: total_s,
    })
}

fn estimate_output_tokens(protocol: CloudProtocol, raw_body: &str) -> f64 {
    let Ok(val) = serde_json::from_str::<Value>(raw_body.trim()) else {
        return 1.0;
    };
    match protocol {
        CloudProtocol::GeminiNative => {
            if let Some(n) = val
                .pointer("/usageMetadata/candidatesTokenCount")
                .and_then(Value::as_f64)
            {
                return n.max(1.0);
            }
        }
        CloudProtocol::AnthropicNative => {
            if let Some(n) = val.pointer("/usage/output_tokens").and_then(Value::as_f64) {
                return n.max(1.0);
            }
        }
        CloudProtocol::OpenAiCompat => {
            if let Some(n) = val
                .pointer("/usage/completion_tokens")
                .and_then(Value::as_f64)
            {
                return n.max(1.0);
            }
        }
    }
    if let Ok(text) = extract_chat_text(protocol, raw_body) {
        ((text.chars().count() as f64) / 4.0).max(1.0)
    } else {
        1.0
    }
}

fn extract_chat_text(protocol: CloudProtocol, raw_body: &str) -> Result<String, BrainError> {
    let val: Value = serde_json::from_str(raw_body.trim())?;
    let text = match protocol {
        CloudProtocol::GeminiNative => val
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            }),
        CloudProtocol::AnthropicNative => {
            val.get("content").and_then(Value::as_array).map(|blocks| {
                blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            })
        }
        CloudProtocol::OpenAiCompat => val
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .or_else(|| {
                val.pointer("/message/content")
                    .and_then(Value::as_str)
                    .map(ToString::to_string)
            }),
    };
    text.map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BrainError::UpstreamError {
            reason: "upstream response contained no assistant text".to_string(),
        })
}

#[cfg(test)]
mod management_tests {
    use super::*;
    use crate::failover::{record_rate_limit, FailoverAction};
    use crate::store::{ensure_dir_0700, write_atomic_0600, BrainStore};
    use crate::sync_lease::{
        issue_share_lease, revoke_share_lease, summarize_share_leases, DeviceSyncTier,
        LeaseIssueRequest,
    };
    use crate::types::{
        ExternalAgentGuardrail, ReasoningEffort, ScenarioSlotKind, BRAIN_CONFIG_SCHEMA,
    };
    use sovereign_proto::MessageOrigin;
    use std::str::FromStr;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn test_private_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let base = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(".cache")
            .join(format!(
                "sv-brain-mgmt-{tag}-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = fs::remove_dir_all(&base);
        ensure_dir_0700(&base).unwrap();
        base
    }

    #[test]
    fn orca_is_strictly_external_rejected_as_primary_and_dirty_brains_json_auto_migrates() {
        let dir = test_private_dir("orca-migrate");
        let store = BrainStore::open_dir(dir.clone());

        // Write a dirty brains.json where Orca was mistakenly saved as local_tool AND primary_endpoint_id,
        // and local-cli-agy had models: [] and "CLI" suffix.
        let dirty = json!({
            "schema": BRAIN_CONFIG_SCHEMA,
            "revision": 3,
            "primary_endpoint_id": "local-cli-orca",
            "reasoning_effort": "auto",
            "quota_failover_enabled": true,
            "endpoints": [
                {
                    "id": "local-cli-orca",
                    "display_name": "Orca",
                    "kind": "local_tool",
                    "provider": "orca",
                    "enabled": true,
                    "installed": true,
                    "logged_in": true,
                    "models": [],
                    "capabilities": ["local", "chat"]
                },
                {
                    "id": "local-cli-agy",
                    "display_name": "Antigravity CLI",
                    "kind": "local_tool",
                    "provider": "agy",
                    "enabled": true,
                    "installed": true,
                    "logged_in": true,
                    "models": [],
                    "capabilities": ["chat"]
                }
            ]
        });
        write_atomic_0600(
            store.brains_path(),
            serde_json::to_string_pretty(&dirty).unwrap().as_bytes(),
        )
        .unwrap();

        // load_config() MUST auto-reconcile instead of quarantining!
        let mut cfg = store
            .load_config()
            .expect("dirty brains.json heals cleanly");
        let orca = cfg.find_endpoint("local-cli-orca").expect("orca kept");
        assert_eq!(orca.kind, BrainKind::ExternalAgent);
        assert_eq!(
            orca.external_guardrail,
            Some(ExternalAgentGuardrail::ReadOnlyQa)
        );
        assert!(!orca.capabilities.contains(&Capability::Local));

        // Primary migrated automatically to local-cli-agy, which also got clean name + non-empty models!
        assert_eq!(cfg.primary_endpoint_id.as_deref(), Some("local-cli-agy"));
        let agy = cfg.find_endpoint("local-cli-agy").unwrap();
        assert_eq!(agy.display_name, "Antigravity");
        assert!(!agy.models.is_empty());
        assert_eq!(agy.selected_model_id.as_deref(), Some("gemini-4-neon"));

        // set_primary on Orca MUST fail cleanly!
        let err = cfg.set_primary("local-cli-orca").unwrap_err();
        assert_eq!(err.code(), "INVALID_ARGUMENT");

        // External Assistant 3-tier guardrail parsing & remote confirm:true hard rejection
        assert_eq!(
            ExternalAgentGuardrail::from_str("ask_only").unwrap(),
            ExternalAgentGuardrail::ReadOnlyQa
        );
        assert_eq!(
            ExternalAgentGuardrail::from_str("local_confirm").unwrap(),
            ExternalAgentGuardrail::LocalConfirmRequired
        );
        assert_eq!(
            ExternalAgentGuardrail::from_str("auto_authorized").unwrap(),
            ExternalAgentGuardrail::AuthorizedAuto
        );
        cfg.set_external_guardrail("local-cli-orca", ExternalAgentGuardrail::AuthorizedAuto)
            .unwrap();
        let remote_err = ExternalAgentGuardrail::AuthorizedAuto
            .validate_inbound_payload(MessageOrigin::RemotePeer, r#"{"confirm":true}"#)
            .unwrap_err();
        assert_eq!(remote_err.code(), "REMOTE_CONFIRM_FORBIDDEN");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_live_management_edit_toggle_delete_accounts_scenarios_reasoning_and_leases() {
        let dir = test_private_dir("live-mgmt");
        let store = BrainStore::open_dir(dir.clone());
        let mut cfg = BrainConfig::empty_cold_start();

        // 1. Add cloud OpenAI endpoint -> guaranteed non-empty curated models & selected_model_id
        let cloud_ep = build_cloud_endpoint(
            "openai",
            None,
            None,
            None,
            None,
            "cloud-openai:slot-primary".to_string(),
            Some("Main Key".to_string()),
            NetworkRouteMode::FollowFlxSmart,
        )
        .unwrap();
        assert!(cloud_ep.models.len() >= 3);
        assert!(cloud_ep.selected_model_id.is_some());
        store
            .set_secret(
                "cloud-openai:slot-primary",
                &SecretString::new("sk-initial-openai-key-1234"),
            )
            .unwrap();
        cfg.upsert_endpoint(cloud_ep);
        cfg.set_primary("cloud-openai").unwrap();

        // Add a local CLI tool + a local privacy engine
        let local_cli = BrainEndpoint {
            id: "local-cli-claude".to_string(),
            display_name: "Claude Code".to_string(),
            kind: BrainKind::LocalTool,
            provider: "claude".to_string(),
            brand_icon_id: Some("claudecode".to_string()),
            enabled: true,
            base_url: None,
            binary_path: Some("/opt/homebrew/bin/claude".to_string()),
            selected_model_id: Some("claude-sonnet-4-5".to_string()),
            models: crate::scanner::default_harness_models("claude"),
            capabilities: vec![Capability::Chat, Capability::Fast, Capability::Delegate],
            account_slots: vec![AccountSlot {
                slot_id: "slot-default".to_string(),
                label: "Default".to_string(),
                config_dir_env: Some("CLAUDE_CONFIG_DIR".to_string()),
                config_dir_path: None,
                vault_key_ref: None,
                status: AccountSlotStatus::Active,
                failure_count: 0,
                last_used_epoch_ms: None,
            }],
            network_route: NetworkRouteMode::FollowFlxSmart,
            external_guardrail: None,
            installed: true,
            logged_in: true,
        };
        let local_ollama = BrainEndpoint {
            id: "local-engine-ollama".to_string(),
            display_name: "Ollama".to_string(),
            kind: BrainKind::LocalTool,
            provider: "ollama".to_string(),
            brand_icon_id: Some("ollama".to_string()),
            enabled: true,
            base_url: Some("http://127.0.0.1:11434".to_string()),
            binary_path: None,
            selected_model_id: Some("qwen3:8b".to_string()),
            models: crate::scanner::default_harness_models("ollama"),
            capabilities: vec![Capability::Local, Capability::Chat, Capability::Fast],
            account_slots: vec![],
            network_route: NetworkRouteMode::Direct,
            external_guardrail: None,
            installed: true,
            logged_in: true,
        };
        cfg.upsert_endpoint(local_cli);
        cfg.upsert_endpoint(local_ollama);

        // 2. select_model
        cfg.select_model("cloud-openai", "gpt-5.2-codex").unwrap();
        assert_eq!(
            cfg.find_endpoint("cloud-openai")
                .unwrap()
                .selected_model_id
                .as_deref(),
            Some("gpt-5.2-codex")
        );

        // 3. edit_endpoint: base_url change WITHOUT new key MUST be rejected!
        let rebind_err = edit_endpoint(
            &mut cfg,
            &store,
            "cloud-openai",
            None,
            Some("https://proxy.example.com/v1".to_string()),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(rebind_err.code(), "BASE_URL_KEY_REBIND_REQUIRED");

        // edit_endpoint: base_url change WITH new key succeeds!
        let edited = edit_endpoint(
            &mut cfg,
            &store,
            "cloud-openai",
            Some("OpenAI Custom".to_string()),
            Some("https://proxy.example.com/v1".to_string()),
            Some(SecretString::new("sk-rebound-new-key-5678")),
            Some(true),
            Some(NetworkRouteMode::ViaFlx),
        )
        .unwrap();
        assert!(edited.base_url_changed);
        assert_eq!(edited.endpoint.display_name, "OpenAI Custom");
        assert_eq!(edited.endpoint.network_route, NetworkRouteMode::ViaFlx);

        // edit_endpoint: LocalTool rejects non-loopback URL!
        let local_err = edit_endpoint(
            &mut cfg,
            &store,
            "local-engine-ollama",
            None,
            Some("https://evil.example.com".to_string()),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(local_err.code(), "LOCAL_ONLY_EGRESS_FORBIDDEN");

        // 4. Multi-account slots for BOTH CloudApi (vault.enc) AND LocalTool (isolated 0700 sandbox dir)!
        let cloud_slot2 = add_account_profile(
            &mut cfg,
            &store,
            "cloud-openai",
            Some("Backup Key".to_string()),
            Some(SecretString::new("sk-backup-openai-9999")),
            None,
        )
        .unwrap();
        assert!(cloud_slot2.vault_key_ref.is_some());
        assert_eq!(
            store
                .get_secret(cloud_slot2.vault_key_ref.as_deref().unwrap())
                .unwrap()
                .unwrap()
                .as_str(),
            "sk-backup-openai-9999"
        );

        let cli_slot2 = add_account_profile(
            &mut cfg,
            &store,
            "local-cli-claude",
            Some("Work Account".to_string()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            cli_slot2.config_dir_env.as_deref(),
            Some("CLAUDE_CONFIG_DIR")
        );
        let sandbox_path = PathBuf::from(cli_slot2.config_dir_path.as_deref().unwrap());
        assert!(sandbox_path.is_dir());

        // Auto-failover toggle + cooldown summary check
        cfg.set_auto_failover(true);
        let t0 = 1_750_000_000_000u64;
        let action = record_rate_limit(
            &mut cfg,
            "cloud-openai",
            "slot-primary",
            Some(120),
            "429 rate limited",
            t0,
        )
        .unwrap();
        assert!(matches!(action, FailoverAction::SwitchedAccountSlot { .. }));
        let primary_summary =
            cfg.find_endpoint("cloud-openai").unwrap().account_slots[0].summary_at(t0 + 10_000);
        assert_eq!(primary_summary.state, "cooldown");
        assert_eq!(primary_summary.cooldown_until_ms, Some(t0 + 120_000));
        assert_eq!(primary_summary.remaining_cooldown_ms, 110_000);

        // remove_account_profile deletes vault key cleanly
        let removed_slot =
            remove_account_profile(&mut cfg, &store, "cloud-openai", &cloud_slot2.slot_id).unwrap();
        assert!(store
            .get_secret(removed_slot.vault_key_ref.as_deref().unwrap())
            .unwrap()
            .is_none());

        // 5. 5 Scenario Preference Slots (chat_plan alias + privacy_local local-only enforcement!)
        assert_eq!(
            ScenarioSlotKind::from_str("chat_plan").unwrap(),
            ScenarioSlotKind::DailyThinking
        );
        cfg.set_scenario_slot(ScenarioSlotKind::DailyThinking, Some("local-cli-claude"))
            .unwrap();
        cfg.set_scenario_slot(ScenarioSlotKind::FastTranslate, Some("cloud-openai"))
            .unwrap();
        // privacy_local MUST reject CloudApi and non-Capability::Local CLI!
        assert_eq!(
            cfg.set_scenario_slot(ScenarioSlotKind::PrivacyLocal, Some("cloud-openai"))
                .unwrap_err()
                .code(),
            "PRIVACY_BLOCKED"
        );
        assert_eq!(
            cfg.set_scenario_slot(ScenarioSlotKind::PrivacyLocal, Some("local-cli-claude"))
                .unwrap_err()
                .code(),
            "PRIVACY_BLOCKED"
        );
        // privacy_local accepts LocalTool with Capability::Local
        cfg.set_scenario_slot(ScenarioSlotKind::PrivacyLocal, Some("local-engine-ollama"))
            .unwrap();
        // Clearing slot -> None (follow primary)
        cfg.set_scenario_slot(ScenarioSlotKind::FastTranslate, None)
            .unwrap();
        assert_eq!(cfg.scenario_slots.fast_translate, None);

        // 6. Reasoning effort & sort_models_by_fastest
        cfg.set_reasoning_effort(ReasoningEffort::High);
        assert_eq!(cfg.reasoning_effort, ReasoningEffort::High);
        let bench_results = vec![
            ModelBenchResult {
                model_id: "gpt-4.1".to_string(),
                benchmark: ModelBenchmark {
                    status: ModelBenchmarkStatus::Available,
                    ttft_ms: Some(420.0),
                    tok_per_sec: Some(50.0),
                    tested_at_epoch_ms: t0,
                },
                retry_after_secs: None,
                suggested_replacement: None,
                error_redacted: None,
            },
            ModelBenchResult {
                model_id: "gpt-4o-mini".to_string(),
                benchmark: ModelBenchmark {
                    status: ModelBenchmarkStatus::Available,
                    ttft_ms: Some(110.0),
                    tok_per_sec: Some(120.0),
                    tested_at_epoch_ms: t0,
                },
                retry_after_secs: None,
                suggested_replacement: None,
                error_redacted: None,
            },
        ];
        apply_benchmarks_to_endpoint(
            cfg.find_endpoint_mut("cloud-openai").unwrap(),
            &bench_results,
            true,
        );
        assert_eq!(
            cfg.find_endpoint("cloud-openai").unwrap().models[0].id,
            "gpt-4o-mini"
        );

        // 7. Toggle disable primary -> rotates primary cleanly; delete_endpoint_with_vault rotates & wipes keys!
        cfg.set_endpoint_enabled("cloud-openai", false).unwrap();
        assert_ne!(cfg.primary_endpoint_id.as_deref(), Some("cloud-openai"));
        cfg.set_primary("cloud-openai").unwrap();
        delete_endpoint_with_vault(&mut cfg, &store, "cloud-openai").unwrap();
        assert!(cfg.find_endpoint("cloud-openai").is_none());
        assert_ne!(cfg.primary_endpoint_id.as_deref(), Some("cloud-openai"));
        assert!(store
            .get_secret("cloud-openai:slot-primary")
            .unwrap()
            .is_none());

        // 8. Share lease issuance, summary & revocation
        let lease = issue_share_lease(
            Some(&dir),
            LeaseIssueRequest {
                lease_id: None,
                issuer_device_id: "mac-studio".to_string(),
                grantee_device_id: Some("friend-mac".to_string()),
                grantee_label: "Friend Q&A".to_string(),
                tier: DeviceSyncTier::ThirdPartySandbox,
                allowed_capabilities: vec![Capability::Chat, Capability::Fast],
                max_requests: 50,
                max_cost_usd: 1.0,
                ttl_ms: 86_400_000,
                guardrail: ExternalAgentGuardrail::AuthorizedAuto,
                now_ms: t0,
            },
        )
        .unwrap();
        assert_eq!(lease.guardrail, ExternalAgentGuardrail::ReadOnlyQa);
        let summary_before = summarize_share_leases(Some(&dir), t0 + 1000).unwrap();
        assert_eq!(summary_before.active, 1);
        assert_eq!(summary_before.revoked, 0);
        revoke_share_lease(Some(&dir), &lease.lease_id, t0 + 2000).unwrap();
        let summary_after = summarize_share_leases(Some(&dir), t0 + 3000).unwrap();
        assert_eq!(summary_after.active, 0);
        assert_eq!(summary_after.revoked, 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
