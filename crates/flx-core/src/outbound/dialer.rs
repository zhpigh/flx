//! Future-proof extensible outbound dialer trait and protocol registry.
//!
//! Decouples the control plane and data plane from hardcoded protocol branches so
//! contemporary proxy protocols (`anytls`, `vless`, `trojan`, `shadowsocks`, `hysteria2`,
//! `wireguard`, `direct`, `reject`) and future post-quantum / mesh / DTN carriers can be
//! registered and hot-swapped cleanly through `DialerRegistry`.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::Serialize;

use crate::config::{OutboundNode, OutboundProtocol};
use crate::outbound::{
    BoxFuture, BoxedStream, DescriptorOutbound, DirectOutbound, HttpConnectOutbound, Outbound,
    OutboundError, RejectOutbound, Socks5Outbound, TargetAddr,
};

/// Cryptographic suite identifier with explicit post-quantum hybrid evolution slots.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CryptoSuiteId {
    /// Classical X25519 key exchange.
    X25519,
    /// Post-quantum hybrid X25519 + ML-KEM-768 (FIPS 203).
    #[serde(rename = "x25519_mlkem768_hybrid")]
    X25519MlKem768Hybrid,
    /// High-margin post-quantum hybrid X25519 + ML-KEM-1024 (FIPS 203 Level 5) evolution slot.
    #[serde(rename = "x25519_mlkem1024_hybrid")]
    X25519MlKem1024Hybrid,
    /// Standard TLS 1.3 (ring/rustls).
    Tls13Standard,
    /// Noise_IKpsk2 (WireGuard / AmneziaWG).
    NoiseIkPsk2,
    /// Stream/AEAD cipher suite (Shadowsocks / SS2022).
    StreamAead,
    /// Cleartext local passthrough (`direct` / local proxy).
    None,
    /// Forward-compatible custom crypto suite identifier.
    Custom(String),
}

impl CryptoSuiteId {
    pub fn as_str(&self) -> &str {
        match self {
            Self::X25519 => "x25519",
            Self::X25519MlKem768Hybrid => "x25519_mlkem768_hybrid",
            Self::X25519MlKem1024Hybrid => "x25519_mlkem1024_hybrid",
            Self::Tls13Standard => "tls13_standard",
            Self::NoiseIkPsk2 => "noise_ikpsk2",
            Self::StreamAead => "stream_aead",
            Self::None => "none",
            Self::Custom(id) => id.as_str(),
        }
    }

    pub const fn is_post_quantum_hybrid(&self) -> bool {
        matches!(
            self,
            Self::X25519MlKem768Hybrid | Self::X25519MlKem1024Hybrid
        )
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "x25519" => Self::X25519,
            "x25519_mlkem768_hybrid" | "hybrid_x25519_ml_kem_768" => Self::X25519MlKem768Hybrid,
            "x25519_mlkem1024_hybrid" | "hybrid_x25519_ml_kem_1024" => Self::X25519MlKem1024Hybrid,
            "tls13" | "tls13_standard" => Self::Tls13Standard,
            "noise_ikpsk2" | "noise" => Self::NoiseIkPsk2,
            "stream_aead" | "aead" => Self::StreamAead,
            "none" | "plain" => Self::None,
            other => Self::Custom(other.to_string()),
        }
    }
}

/// Carrier class abstracting terrestrial real-time streams, proximity meshes, and DTN bundles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CarrierKind {
    /// Continuous low-latency byte stream or datagram carrier (TCP / TLS / QUIC / UDP).
    #[default]
    RealtimeStream,
    /// Proximity / local radio / LAN peer-to-peer mesh carrier.
    NearFieldMesh,
    /// Store-and-forward Delay-Tolerant Networking bundle carrier.
    DelayTolerantBundle,
}

impl CarrierKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RealtimeStream => "realtime_stream",
            Self::NearFieldMesh => "near_field_mesh",
            Self::DelayTolerantBundle => "delay_tolerant_bundle",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "realtime_stream" | "stream" => Some(Self::RealtimeStream),
            "near_field_mesh" | "near_field" | "mesh" => Some(Self::NearFieldMesh),
            "delay_tolerant_bundle" | "dtn" | "bundle" => Some(Self::DelayTolerantBundle),
            _ => None,
        }
    }
}

/// Pluggable transport capability metadata reported by every `OutboundDialer` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransportPolymorph {
    pub protocol_id: String,
    pub carrier: CarrierKind,
    pub crypto_suite: CryptoSuiteId,
    pub evolution_crypto_slot: CryptoSuiteId,
    pub supports_multiplex: bool,
    pub supports_padding: bool,
    pub supports_udp: bool,
    pub tags: Vec<String>,
}

impl TransportPolymorph {
    pub fn realtime(protocol_id: impl Into<String>, crypto_suite: CryptoSuiteId) -> Self {
        Self {
            protocol_id: protocol_id.into(),
            carrier: CarrierKind::RealtimeStream,
            crypto_suite,
            evolution_crypto_slot: CryptoSuiteId::X25519MlKem1024Hybrid,
            supports_multiplex: false,
            supports_padding: false,
            supports_udp: false,
            tags: Vec::new(),
        }
    }
}

/// Per-dial invocation context allowing future carrier/crypto negotiation overrides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialContext {
    pub target: TargetAddr,
    pub sni_override: Option<String>,
    pub preferred_crypto: Option<CryptoSuiteId>,
    pub preferred_carrier: Option<CarrierKind>,
}

impl DialContext {
    pub fn new(target: TargetAddr) -> Self {
        Self {
            target,
            sni_override: None,
            preferred_crypto: None,
            preferred_carrier: None,
        }
    }
}

/// Pluggable async outbound protocol dialer registered inside `DialerRegistry`.
pub trait OutboundDialer: Send + Sync + fmt::Debug {
    /// Canonical lowercase protocol key (e.g. `"anytls"`, `"vless"`, `"direct"`).
    fn protocol_id(&self) -> &str;

    /// Polymorphic carrier/cryptography capability metadata for runtime discovery.
    fn descriptor(&self) -> TransportPolymorph;

    /// Construct an executable `Outbound` handle bound to `node` (may hold session pools).
    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError>;

    /// Dial `ctx.target` directly through `node` using this protocol plugin.
    fn dial_node<'a>(
        &'a self,
        node: &'a OutboundNode,
        ctx: &'a DialContext,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let outbound = self.build(node)?;
            outbound.connect(&ctx.target).await
        })
    }
}

/// Extensible protocol dialer registry eliminating hardcoded dead protocol branches.
#[derive(Debug, Default, Clone)]
pub struct DialerRegistry {
    dialers: BTreeMap<String, Arc<dyn OutboundDialer>>,
    aliases: BTreeMap<String, String>,
}

impl DialerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct a registry pre-populated with `flx-core` built-in dialers
    /// (`direct`, `reject`, `socks5`, `http_connect`).
    pub fn with_core_defaults() -> Self {
        let mut reg = Self::new();
        reg.register(Arc::new(DirectDialer));
        reg.register(Arc::new(RejectDialer));
        reg.register(Arc::new(Socks5Dialer));
        reg.register(Arc::new(HttpConnectDialer));
        reg.register_alias("socks", "socks5");
        reg.register_alias("http", "http_connect");
        reg.register_alias("https", "http_connect");
        reg.register_alias("block", "reject");
        reg
    }

    /// Register (or hot-replace) an `OutboundDialer` plugin by its `protocol_id`.
    pub fn register(&mut self, dialer: Arc<dyn OutboundDialer>) {
        let key = normalize_protocol_key(dialer.protocol_id());
        if !key.is_empty() {
            self.dialers.insert(key, dialer);
        }
    }

    /// Register a protocol alias pointing at a canonical registered `protocol_id`.
    pub fn register_alias(&mut self, alias: impl Into<String>, canonical: impl Into<String>) {
        let a = normalize_protocol_key(&alias.into());
        let c = normalize_protocol_key(&canonical.into());
        if !a.is_empty() && !c.is_empty() {
            self.aliases.insert(a, c);
        }
    }

    /// Resolve a dialer by protocol ID or alias (ASCII case-insensitive).
    pub fn get(&self, protocol_id: &str) -> Option<Arc<dyn OutboundDialer>> {
        let key = normalize_protocol_key(protocol_id);
        if let Some(d) = self.dialers.get(&key) {
            return Some(Arc::clone(d));
        }
        let target = self.aliases.get(&key)?;
        self.dialers.get(target).cloned()
    }

    /// Resolve the dialer for a declarative `OutboundNode`.
    ///
    /// Security invariant (P1-1):
    /// 1. Built-in / registered protocols (`node.protocol.as_str()`) ALWAYS resolve strictly to their
    ///    own dialer and can NEVER be overridden or downgraded by `transport_options["protocol_plugin"]`.
    /// 2. Only when `node.protocol` has no registered dialer may a custom `protocol_plugin` resolve,
    ///    and it is strictly forbidden from resolving to cleartext/built-in downgrade dialers
    ///    (`direct`, `reject`, `socks5`, `http_connect`).
    pub fn resolve_for_node(&self, node: &OutboundNode) -> Option<Arc<dyn OutboundDialer>> {
        if let Some(d) = self.get(node.protocol.as_str()) {
            return Some(d);
        }
        if let Some(custom_id) = node
            .transport_options
            .get("protocol_plugin")
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            && let Some(d) = self.get(custom_id)
        {
            let target_id = normalize_protocol_key(d.protocol_id());
            if !matches!(
                target_id.as_str(),
                "direct" | "reject" | "socks5" | "http_connect"
            ) {
                return Some(d);
            }
        }
        None
    }

    /// Build an executable `Outbound` for `node` via the registered dialer, or return a
    /// fail-closed `DescriptorOutbound` if no dialer is registered (NEVER silently falls back to Direct).
    pub fn build_outbound(&self, node: &OutboundNode) -> Arc<dyn Outbound> {
        if let Some(dialer) = self.resolve_for_node(node)
            && let Ok(outbound) = dialer.build(node)
        {
            return outbound;
        }
        Arc::new(DescriptorOutbound {
            name: node.name.clone(),
            protocol: node.protocol,
        })
    }

    /// List polymorphic descriptors for all currently registered dialers in deterministic order.
    pub fn list_descriptors(&self) -> Vec<TransportPolymorph> {
        self.dialers.values().map(|d| d.descriptor()).collect()
    }

    pub fn len(&self) -> usize {
        self.dialers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.dialers.is_empty()
    }
}

fn normalize_protocol_key(raw: &str) -> String {
    raw.trim().to_ascii_lowercase().replace('-', "_")
}

#[derive(Debug, Default)]
pub struct DirectDialer;

impl OutboundDialer for DirectDialer {
    fn protocol_id(&self) -> &str {
        "direct"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("direct", CryptoSuiteId::None);
        d.supports_udp = true;
        d.tags = vec!["builtin".into(), "direct_egress".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(DirectOutbound::new(node.name.clone())))
    }
}

#[derive(Debug, Default)]
pub struct RejectDialer;

impl OutboundDialer for RejectDialer {
    fn protocol_id(&self) -> &str {
        "reject"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("reject", CryptoSuiteId::None);
        d.tags = vec!["builtin".into(), "fail_closed".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(RejectOutbound::new(node.name.clone())))
    }
}

#[derive(Debug, Default)]
pub struct Socks5Dialer;

impl OutboundDialer for Socks5Dialer {
    fn protocol_id(&self) -> &str {
        "socks5"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("socks5", CryptoSuiteId::None);
        d.tags = vec!["rfc1928".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(Socks5Outbound::new(
            node.name.clone(),
            node.server.clone(),
            node.port,
        )))
    }
}

#[derive(Debug, Default)]
pub struct HttpConnectDialer;

impl OutboundDialer for HttpConnectDialer {
    fn protocol_id(&self) -> &str {
        "http_connect"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("http_connect", CryptoSuiteId::None);
        d.tags = vec!["rfc9110".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(HttpConnectOutbound::new(
            node.name.clone(),
            node.server.clone(),
            node.port,
        )))
    }
}

/// Helper to construct a fail-closed `DescriptorOutbound` for unregistered protocols.
pub fn descriptor_only_outbound(
    name: impl Into<String>,
    protocol: OutboundProtocol,
) -> Arc<dyn Outbound> {
    Arc::new(DescriptorOutbound {
        name: name.into(),
        protocol,
    })
}
