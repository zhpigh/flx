//! Pluggable `OutboundDialer` protocol implementations registered into `DialerRegistry`.
//!
//! Eliminates hardcoded protocol match chains by registering every dialable protocol
//! (`anytls`, `vless`, `trojan`, `shadowsocks`, `shadowsocks_2022`, `hysteria2`, `tuic`,
//! `wireguard`, plus core `direct`, `reject`, `socks5`, `http_connect`) with future-ready
//! `CryptoSuiteId` / `CarrierKind` / `TransportPolymorph` metadata.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::{
    CryptoSuiteId, DialerRegistry, Outbound, OutboundDialer, OutboundError, OutboundNode,
    TargetAddr, TransportPolymorph,
};

use crate::aead::AeadCipher;
use crate::anytls::AnyTlsOutbound;
use crate::builder::{build_stream_transport, build_tls_config};
use crate::hysteria2::{BrutalConfig, Hysteria2Outbound};
use crate::ss::ShadowsocksOutbound;
use crate::ss2022::{Ss2022Cipher, Ss2022Outbound, decode_ss2022_psk};
use crate::trojan::TrojanOutbound;
use crate::tuic::TuicOutbound;
use crate::vless::{VlessOutbound, parse_uuid};
use crate::wg_outbound::WireGuardOutbound;

/// Build a fresh `DialerRegistry` containing all core + P0 `flx-proto` protocol dialers.
pub fn default_dialer_registry() -> DialerRegistry {
    let mut reg = DialerRegistry::with_core_defaults();
    reg.register(Arc::new(AnyTlsDialer));
    reg.register(Arc::new(VlessDialer));
    reg.register(Arc::new(TrojanDialer));
    reg.register(Arc::new(ShadowsocksDialer));
    reg.register(Arc::new(Shadowsocks2022Dialer));
    reg.register(Arc::new(Hysteria2Dialer));
    reg.register(Arc::new(TuicDialer));
    reg.register(Arc::new(WireGuardDialer));

    reg.register_alias("ss", "shadowsocks");
    reg.register_alias("ss2022", "shadowsocks_2022");
    reg.register_alias("shadowsocks2022", "shadowsocks_2022");
    reg.register_alias("hy2", "hysteria2");
    reg.register_alias("wg", "wireguard");
    reg
}

/// Shared default `DialerRegistry` singleton used by `build_proto_outbound`.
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
                "missing VLESS UUID credential".to_string(),
            ));
        }
        let uuid = parse_uuid(raw_uuid)?;
        let flow = node
            .transport_options
            .get("flow")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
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

#[derive(Debug, Default)]
pub struct Hysteria2Dialer;

impl OutboundDialer for Hysteria2Dialer {
    fn protocol_id(&self) -> &str {
        "hysteria2"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("hysteria2", CryptoSuiteId::Tls13Standard);
        d.supports_multiplex = true;
        d.supports_udp = true;
        d.tags = vec!["quic".into(), "brutal_cc".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        if node.server.trim().is_empty() || node.port == 0 {
            return Err(OutboundError::HandshakeFailed(
                "Hysteria2 node missing valid server/port".to_string(),
            ));
        }
        let pw = node.credential_ref.as_deref().unwrap_or("");
        if pw.contains('\r') || pw.contains('\n') {
            return Err(OutboundError::HandshakeFailed(
                "Hysteria2 password contains forbidden CR/LF characters".to_string(),
            ));
        }
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let tls = build_tls_config(node, &["h3"]);
        let mut brutal = BrutalConfig::default();
        if let Some(up) = parse_mbps_opt(&node.transport_options, &["up_mbps", "up"]) {
            brutal.tx_bps = up.saturating_mul(1_000_000);
        }
        if let Some(down) = parse_mbps_opt(&node.transport_options, &["down_mbps", "down"]) {
            brutal.rx_bps = down.saturating_mul(1_000_000);
        }
        Ok(Arc::new(
            Hysteria2Outbound::with_target(node.name.clone(), target, pw, brutal, tls)
                .with_global_bootstrap_dns(),
        ))
    }
}

#[derive(Debug, Default)]
pub struct TuicDialer;

impl OutboundDialer for TuicDialer {
    fn protocol_id(&self) -> &str {
        "tuic"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("tuic", CryptoSuiteId::Tls13Standard);
        d.supports_multiplex = true;
        d.supports_udp = true;
        d.tags = vec!["quic".into(), "tuic_v5".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let tls = build_tls_config(node, &["tuic"]);
        let uuid = node
            .transport_options
            .get("uuid")
            .and_then(|u| parse_uuid(u).ok())
            .unwrap_or([0u8; 16]);
        let pw = node.credential_ref.as_deref().unwrap_or("");
        Ok(Arc::new(TuicOutbound::with_target(
            node.name.clone(),
            target,
            uuid,
            pw,
            tls,
        )))
    }
}

#[derive(Debug, Default)]
pub struct WireGuardDialer;

impl OutboundDialer for WireGuardDialer {
    fn protocol_id(&self) -> &str {
        "wireguard"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("wireguard", CryptoSuiteId::NoiseIkPsk2);
        d.supports_udp = true;
        d.tags = vec!["l3_tunnel".into(), "amnezia_wg_ready".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let local_private = decode_key32(
            node.transport_options
                .get("private_key")
                .map(String::as_str)
                .or(node.credential_ref.as_deref()),
        );
        let peer_public = decode_key32(
            node.transport_options
                .get("peer_public_key")
                .or_else(|| node.transport_options.get("public_key"))
                .map(String::as_str),
        );
        let psk = node
            .transport_options
            .get("preshared_key")
            .and_then(|s| decode_key32_opt(s));
        Ok(Arc::new(WireGuardOutbound::new(
            node.name.clone(),
            target,
            local_private,
            peer_public,
            psk,
            None,
        )))
    }
}

fn decode_key32_opt(raw: &str) -> Option<[u8; 32]> {
    let bytes = STANDARD.decode(raw.trim()).ok()?;
    if bytes.len() != 32 {
        return None;
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Some(out)
}

fn decode_key32(raw: Option<&str>) -> [u8; 32] {
    raw.and_then(decode_key32_opt).unwrap_or([0u8; 32])
}

fn parse_mbps_opt(opts: &BTreeMap<String, String>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(raw) = opts.get(*key) {
            let trimmed = raw.trim();
            let digits = trimmed
                .split_whitespace()
                .next()
                .unwrap_or(trimmed)
                .trim_end_matches(|c: char| !c.is_ascii_digit());
            if let Ok(val) = digits.parse::<u64>() {
                return Some(val);
            }
        }
    }
    None
}
