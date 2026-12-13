//! Future-proof connectivity abstractions for the next 100 years (ADR 0005).
//!
//! Thin, zero-heavy-dependency traits & descriptors keeping `flx-core` decoupled from
//! terrestrial IPv4/TCP assumptions and pre-quantum key exchange:
//! 1. `KeyExchangeSuite` (`X25519` + post-quantum hybrid `HybridX25519MlKem768`)
//! 2. `IntentRoute` (AI intent-level connectivity request -> safe ephemeral channel plan)
//! 3. `TransportMedium` (medium-agnostic transport abstraction: IP, QUIC, HTTPS relay,
//!    near-field mesh, Delay-Tolerant Networking / DTN).

use serde::{Deserialize, Serialize};

use crate::plane::{MAX_UNTRUSTED_TTL_SECS, PlaneContext, QosClass};
use crate::safety::{AntiSelfLockoutPins, GuardrailError};

/// Pluggable key exchange suites with post-quantum hybrid readiness (harvest-now-decrypt-later defense).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum KeyExchangeSuite {
    /// Classical Curve25519 Diffie-Hellman (RFC 7748).
    X25519,
    /// Post-quantum hybrid X25519 + ML-KEM-768 (FIPS 203) key encapsulation descriptor.
    #[default]
    #[serde(rename = "hybrid_x25519_ml_kem_768")]
    HybridX25519MlKem768,
}

impl KeyExchangeSuite {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X25519 => "x25519",
            Self::HybridX25519MlKem768 => "hybrid_x25519_ml_kem_768",
        }
    }

    pub const fn is_post_quantum_hybrid(self) -> bool {
        matches!(self, Self::HybridX25519MlKem768)
    }

    pub const fn wire_key_share_bytes(self) -> usize {
        match self {
            Self::X25519 => 32,
            // 32B X25519 public key + 1184B ML-KEM-768 encapsulation key
            Self::HybridX25519MlKem768 => 32 + 1184,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "x25519" => Some(Self::X25519),
            "hybrid_x25519_ml_kem_768"
            | "hybrid_x25519_ml_kem768"
            | "x25519mlkem768"
            | "pq_hybrid" => Some(Self::HybridX25519MlKem768),
            _ => None,
        }
    }
}

/// Offered key exchange suite list in preference order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyExchangeOffer {
    pub offered: Vec<KeyExchangeSuite>,
    pub require_post_quantum: bool,
}

impl Default for KeyExchangeOffer {
    fn default() -> Self {
        Self {
            offered: vec![
                KeyExchangeSuite::HybridX25519MlKem768,
                KeyExchangeSuite::X25519,
            ],
            require_post_quantum: false,
        }
    }
}

/// Pluggable key exchange suite negotiator trait.
pub trait KeyExchangeNegotiator: Send + Sync {
    fn negotiate(
        &self,
        local: &KeyExchangeOffer,
        peer: &KeyExchangeOffer,
    ) -> Option<KeyExchangeSuite>;
}

/// Default preference-ordered negotiator honoring `require_post_quantum` on either side.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultKeyExchangeNegotiator;

impl KeyExchangeNegotiator for DefaultKeyExchangeNegotiator {
    fn negotiate(
        &self,
        local: &KeyExchangeOffer,
        peer: &KeyExchangeOffer,
    ) -> Option<KeyExchangeSuite> {
        let must_pq = local.require_post_quantum || peer.require_post_quantum;
        for suite in &local.offered {
            if must_pq && !suite.is_post_quantum_hybrid() {
                continue;
            }
            if peer.offered.contains(suite) {
                return Some(*suite);
            }
        }
        None
    }
}

/// Medium-agnostic transport bearer so the `flx` kernel is never locked into terrestrial IPv4/TCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransportMedium {
    #[default]
    IpInternet,
    QuicDatagram,
    HttpsRelay,
    LocalNearFieldMesh,
    DelayTolerantDtn,
}

impl TransportMedium {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IpInternet => "ip_internet",
            Self::QuicDatagram => "quic_datagram",
            Self::HttpsRelay => "https_relay",
            Self::LocalNearFieldMesh => "local_near_field_mesh",
            Self::DelayTolerantDtn => "delay_tolerant_dtn",
        }
    }

    pub const fn supports_store_and_forward(self) -> bool {
        matches!(self, Self::DelayTolerantDtn)
    }

    pub const fn supports_realtime_datagrams(self) -> bool {
        matches!(self, Self::QuicDatagram | Self::LocalNearFieldMesh)
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ip_internet" | "ip" => Some(Self::IpInternet),
            "quic_datagram" | "quic" => Some(Self::QuicDatagram),
            "https_relay" | "relay" => Some(Self::HttpsRelay),
            "local_near_field_mesh" | "near_field" | "ble_wifi_direct" => {
                Some(Self::LocalNearFieldMesh)
            }
            "delay_tolerant_dtn" | "dtn" => Some(Self::DelayTolerantDtn),
            _ => None,
        }
    }
}

/// Static capability descriptor reported by any `MediumTransport` implementation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediumCapabilities {
    pub medium: TransportMedium,
    pub max_payload_bytes: usize,
    pub supports_datagram: bool,
    pub supports_store_and_forward: bool,
    pub supported_kex: Vec<KeyExchangeSuite>,
}

/// Thin medium-agnostic bearer trait for future radio, near-field, relay, and DTN links.
pub trait MediumTransport: Send + Sync {
    fn medium(&self) -> TransportMedium;
    fn capabilities(&self) -> MediumCapabilities;
}

/// AI intent-level connectivity request (goal-driven rather than hard-coded node names).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentRoute {
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qos_class: Option<QosClass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_latency_ms: Option<u32>,
    #[serde(default = "default_intent_ttl")]
    pub ttl_secs: u64,
    #[serde(default)]
    pub preferred_medium: TransportMedium,
    #[serde(default)]
    pub preferred_kex: KeyExchangeSuite,
    #[serde(default)]
    pub plane_context: PlaneContext,
}

const fn default_intent_ttl() -> u64 {
    120
}

/// Action chosen by `plan_intent_route` obeying Anti-Self-Lockout and taint isolation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentChannelStrategy {
    IsolatedLocalProxy,
    EphemeralRuleLease,
    DirectPinnedBypass,
}

/// Resolved execution plan for an `IntentRoute`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentRoutePlan {
    pub target: String,
    pub strategy: IntentChannelStrategy,
    pub selected_outbound: String,
    pub medium: TransportMedium,
    pub kex: KeyExchangeSuite,
    pub ttl_secs: u64,
    pub qos_class: QosClass,
    pub isolated: bool,
}

/// Validate and map an AI `IntentRoute` into a safe, bounded `IntentRoutePlan`.
/// Enforces:
/// - Anti-Self-Lockout pins (pinned hosts stay `DirectPinnedBypass` and cannot be hijacked)
/// - `UntrustedExternal` taint isolation (forces `IsolatedLocalProxy` + `ttl_secs <= 300s`)
/// - QoS-aware transport medium selection (`RealtimeAv`/`SpatialSensor` prefer `QuicDatagram`)
pub fn plan_intent_route(
    intent: &IntentRoute,
    available_outbounds: &[String],
    pins: &AntiSelfLockoutPins,
) -> Result<IntentRoutePlan, GuardrailError> {
    let target = intent.target.trim();
    if target.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "target",
            "intent target cannot be empty",
        ));
    }
    if intent.ttl_secs == 0 || intent.ttl_secs > 86_400 {
        return Err(GuardrailError::invalid_argument(
            "ttl_secs",
            "ttl_secs must be between 1 and 86400",
        ));
    }
    if intent.plane_context.trust.is_untrusted() && intent.ttl_secs > MAX_UNTRUSTED_TTL_SECS {
        return Err(GuardrailError::tainted(
            "intent.connect",
            &format!("untrusted_external intent TTL must be <= {MAX_UNTRUSTED_TTL_SECS}s"),
        ));
    }

    let qos = intent
        .qos_class
        .or(intent.plane_context.qos_class)
        .unwrap_or(QosClass::ControlTunnel);

    // Pinned hosts (loopback / control plane / LLM APIs) are never redirected by AI intents.
    let host_only = extract_host_from_target(target);
    if pins.is_pinned_host(&host_only) {
        return Ok(IntentRoutePlan {
            target: target.to_string(),
            strategy: IntentChannelStrategy::DirectPinnedBypass,
            selected_outbound: "direct".to_string(),
            medium: TransportMedium::IpInternet,
            kex: intent.preferred_kex,
            ttl_secs: intent.ttl_secs,
            qos_class: qos,
            isolated: true,
        });
    }

    let selected_outbound = select_outbound_for_intent(intent, available_outbounds);
    let medium = match qos {
        QosClass::RealtimeAv | QosClass::SpatialSensor
            if intent.preferred_medium == TransportMedium::IpInternet =>
        {
            TransportMedium::QuicDatagram
        }
        _ => intent.preferred_medium,
    };

    // Always prefer isolated local proxy for untrusted callers or when max_latency/region scoping is requested.
    let strategy = if intent.plane_context.trust.is_untrusted()
        || intent.preferred_region.is_some()
        || intent.capability.is_some()
    {
        IntentChannelStrategy::IsolatedLocalProxy
    } else {
        IntentChannelStrategy::EphemeralRuleLease
    };

    Ok(IntentRoutePlan {
        target: target.to_string(),
        strategy: strategy.clone(),
        selected_outbound,
        medium,
        kex: intent.preferred_kex,
        ttl_secs: intent.ttl_secs,
        qos_class: qos,
        isolated: strategy == IntentChannelStrategy::IsolatedLocalProxy,
    })
}

fn select_outbound_for_intent(intent: &IntentRoute, available: &[String]) -> String {
    if let Some(ref region) = intent.preferred_region {
        let needle = region.trim().to_ascii_lowercase();
        if !needle.is_empty()
            && let Some(found) = available
                .iter()
                .find(|name| name.to_ascii_lowercase().contains(&needle))
        {
            return found.clone();
        }
    }
    if let Some(ref cap) = intent.capability {
        let needle = cap.trim().to_ascii_lowercase();
        if !needle.is_empty()
            && let Some(found) = available
                .iter()
                .find(|name| name.to_ascii_lowercase().contains(&needle))
        {
            return found.clone();
        }
    }
    available
        .iter()
        .find(|n| n.as_str() != "direct" && n.as_str() != "reject")
        .cloned()
        .unwrap_or_else(|| "direct".to_string())
}

fn extract_host_from_target(raw: &str) -> String {
    let without_scheme = raw.split_once("://").map(|(_, rest)| rest).unwrap_or(raw);
    let authority = without_scheme.split('/').next().unwrap_or("");
    if let Some(bracketed) = authority.strip_prefix('[')
        && let Some((ipv6, _)) = bracketed.split_once(']')
    {
        return ipv6.to_string();
    }
    authority
        .split(':')
        .next()
        .unwrap_or(authority)
        .trim()
        .to_string()
}
