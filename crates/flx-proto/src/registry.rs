//! Pluggable `OutboundDialer` protocol implementations registered into `DialerRegistry`.
//!
//! Eliminates hardcoded protocol match chains by registering every dialable protocol
//! (`anytls`, `vless`, `trojan`, `shadowsocks`, `shadowsocks_2022`, `hysteria2`, `tuic`,
//! `wireguard`, plus core `direct`, `reject`, `socks5`, `http_connect`) with future-ready
//! `CryptoSuiteId` / `CarrierKind` / `TransportPolymorph` metadata.

use std::sync::{Arc, OnceLock};

use flx_core::{
    CryptoSuiteId, DialerRegistry, Outbound, OutboundDialer, OutboundError, OutboundNode,
    TargetAddr, TransportPolymorph,
};

use crate::aead::AeadCipher;
use crate::anytls::AnyTlsOutbound;
use crate::builder::{build_stream_transport, extract_reality_params, is_reality_node};
pub use crate::registry_udp::{Hysteria2Dialer, TuicDialer, WireGuardDialer};
use crate::ss::ShadowsocksOutbound;
use crate::ss2022::{Ss2022Cipher, Ss2022Outbound, decode_ss2022_psk};
use crate::ssh::SshDialer;
use crate::transport::ValidatedRealityConfig;
use crate::trojan::TrojanOutbound;
use crate::vless::{VlessOutbound, parse_uuid};
use crate::vmess_outbound::{VmessOutbound, VmessSecurity};

/// Build a fresh `DialerRegistry` containing all core + P0 `flx-proto` protocol dialers.
pub fn default_dialer_registry() -> DialerRegistry {
    let mut reg = DialerRegistry::with_core_defaults();
    reg.register(Arc::new(AnyTlsDialer));
    reg.register(Arc::new(VlessDialer));
    reg.register(Arc::new(VmessDialer));
    reg.register(Arc::new(TrojanDialer));
    reg.register(Arc::new(ShadowsocksDialer));
    reg.register(Arc::new(Shadowsocks2022Dialer));
    reg.register(Arc::new(Hysteria2Dialer));
    reg.register(Arc::new(TuicDialer));
    reg.register(Arc::new(WireGuardDialer));
    reg.register(Arc::new(SshDialer));

    reg.register_alias("any_tls", "anytls");
    reg.register_alias("vmess_aead", "vmess");

    reg.register_alias("ss", "shadowsocks");
    reg.register_alias("ss2022", "shadowsocks_2022");
    reg.register_alias("shadowsocks2022", "shadowsocks_2022");
    reg.register_alias("hy2", "hysteria2");
    reg.register_alias("wg", "wireguard");
    reg.register_alias("amnezia_wg", "wireguard");
    reg.register_alias("awg", "wireguard");
    reg
}

/// Shared default `DialerRegistry` singleton (`Arc`) injected into `ControlPlane` and `build_proto_outbound`.
pub fn global_dialer_registry_arc() -> Arc<DialerRegistry> {
    static REGISTRY: OnceLock<Arc<DialerRegistry>> = OnceLock::new();
    Arc::clone(REGISTRY.get_or_init(|| Arc::new(default_dialer_registry())))
}

/// Shared default `DialerRegistry` singleton reference used by `build_proto_outbound`.
pub fn global_dialer_registry() -> &'static DialerRegistry {
    static REGISTRY: OnceLock<DialerRegistry> = OnceLock::new();
    REGISTRY.get_or_init(default_dialer_registry)
}

#[derive(Debug, Default)]
pub struct AnyTlsDialer;

impl OutboundDialer for AnyTlsDialer {
    fn protocol_id(&self) -> &str {
        "anytls"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("anytls", CryptoSuiteId::Tls13Standard);
        d.evolution_crypto_slot = CryptoSuiteId::X25519MlKem1024Hybrid;
        d.supports_multiplex = true;
        d.supports_padding = true;
        d.tags = vec![
            "anti_tls_in_tls".into(),
            "session_pool".into(),
            "pq_ready".into(),
        ];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(AnyTlsOutbound::from_node(node)))
    }
}

#[derive(Debug, Default)]
pub struct VlessDialer;

impl OutboundDialer for VlessDialer {
    fn protocol_id(&self) -> &str {
        "vless"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("vless", CryptoSuiteId::Tls13Standard);
        d.supports_udp = true;
        d.tags = vec!["reality".into(), "xtls_vision".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let raw_uuid = node.credential_ref.as_deref().unwrap_or("").trim();
        if raw_uuid.is_empty() {
            return Err(OutboundError::HandshakeFailed(
                "missing VLESS UUID credential".into(),
            ));
        }
        let uuid = parse_uuid(raw_uuid)?;
        if is_reality_node(&node.transport_options) {
            ValidatedRealityConfig::from_params(&extract_reality_params(node))?;
        }
        let flow = node
            .transport_options
            .get("flow")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "none");
        let transport = build_stream_transport(node, false);
        Ok(Arc::new(VlessOutbound::with_transport(
            node.name.clone(),
            target,
            uuid,
            flow,
            transport,
        )))
    }
}

#[derive(Debug, Default)]
pub struct VmessDialer;

impl OutboundDialer for VmessDialer {
    fn protocol_id(&self) -> &str {
        "vmess"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("vmess", CryptoSuiteId::StreamAead);
        d.tags = vec!["vmess_aead".into(), "pluggable_transport".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let raw_uuid = node
            .credential_ref
            .as_deref()
            .or_else(|| node.transport_options.get("uuid").map(String::as_str))
            .unwrap_or("")
            .trim();
        if raw_uuid.is_empty() {
            return Err(OutboundError::HandshakeFailed(
                "missing VMess UUID credential".into(),
            ));
        }
        let uuid = parse_uuid(raw_uuid)?;
        let sec = node
            .transport_options
            .get("cipher")
            .or_else(|| node.transport_options.get("scy"))
            .map(|s| VmessSecurity::parse(s))
            .unwrap_or(VmessSecurity::Aes128Gcm);
        let transport = build_stream_transport(node, false);
        Ok(Arc::new(VmessOutbound::with_transport(
            node.name.clone(),
            target,
            uuid,
            sec,
            transport,
        )))
    }
}

#[derive(Debug, Default)]
pub struct TrojanDialer;

impl OutboundDialer for TrojanDialer {
    fn protocol_id(&self) -> &str {
        "trojan"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("trojan", CryptoSuiteId::Tls13Standard);
        d.tags = vec!["tls_camouflage".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let pw = node.credential_ref.as_deref().unwrap_or("");
        let transport = build_stream_transport(node, true);
        Ok(Arc::new(TrojanOutbound::with_transport(
            node.name.clone(),
            target,
            pw,
            transport,
        )))
    }
}

#[derive(Debug, Default)]
pub struct ShadowsocksDialer;

impl OutboundDialer for ShadowsocksDialer {
    fn protocol_id(&self) -> &str {
        "shadowsocks"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("shadowsocks", CryptoSuiteId::StreamAead);
        d.supports_udp = true;
        d.tags = vec!["aead_lazy_salt".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        let cipher_raw = node
            .transport_options
            .get("cipher")
            .or_else(|| node.transport_options.get("method"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        // Auto-route SS-2022 ciphers declared on Clash/Shadowrocket `type: ss` nodes to Ss2022Outbound.
        if let Some(raw) = cipher_raw
            && Ss2022Cipher::parse(raw).is_some()
        {
            return Shadowsocks2022Dialer.build(node);
        }
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let cipher = match cipher_raw {
            Some(raw) => AeadCipher::parse_ss(raw).ok_or_else(|| {
                OutboundError::HandshakeFailed(format!(
                    "unsupported or non-AEAD Shadowsocks cipher '{raw}'"
                ))
            })?,
            None => AeadCipher::Aes256Gcm,
        };
        let pw = node.credential_ref.as_deref().unwrap_or("");
        let transport = build_stream_transport(node, false);
        Ok(Arc::new(ShadowsocksOutbound::with_transport(
            node.name.clone(),
            target,
            cipher,
            pw,
            transport,
        )))
    }
}

#[derive(Debug, Default)]
pub struct Shadowsocks2022Dialer;

impl OutboundDialer for Shadowsocks2022Dialer {
    fn protocol_id(&self) -> &str {
        "shadowsocks_2022"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("shadowsocks_2022", CryptoSuiteId::StreamAead);
        d.supports_udp = true;
        d.tags = vec!["blake3_kdf".into(), "replay_guard".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let cipher = match node
            .transport_options
            .get("cipher")
            .or_else(|| node.transport_options.get("method"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            Some(raw) => Ss2022Cipher::parse(raw).ok_or_else(|| {
                OutboundError::HandshakeFailed(format!("unsupported SS2022 cipher '{raw}'"))
            })?,
            None => Ss2022Cipher::Blake3Aes256Gcm,
        };
        let psk_raw = node.credential_ref.as_deref().unwrap_or("");
        let psk = decode_ss2022_psk(psk_raw, cipher.key_len())?;
        let transport = build_stream_transport(node, false);
        let out =
            Ss2022Outbound::with_transport(node.name.clone(), target, cipher, psk, transport)?;
        Ok(Arc::new(out))
    }
}
