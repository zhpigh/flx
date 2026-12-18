//! QUIC / UDP `OutboundDialer` implementations (`Hysteria2`, `Tuic`, `WireGuard`).

use std::collections::BTreeMap;
use std::sync::Arc;

use flx_core::{
    CryptoSuiteId, Outbound, OutboundDialer, OutboundError, OutboundNode, TargetAddr,
    TransportPolymorph,
};

use crate::builder::build_tls_config;
use crate::hysteria2::{BrutalConfig, Hysteria2Outbound};
use crate::tuic::TuicOutbound;
use crate::vless::parse_uuid;
use crate::wg_outbound::WireGuardOutbound;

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
            brutal.tx_bps = up.clamp(1, 100_000).saturating_mul(1_000_000);
        }
        if let Some(down) = parse_mbps_opt(&node.transport_options, &["down_mbps", "down"]) {
            brutal.rx_bps = down.clamp(1, 100_000).saturating_mul(1_000_000);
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
        if node.server.trim().is_empty() || node.port == 0 {
            return Err(OutboundError::HandshakeFailed(
                "TUIC node missing valid server/port".to_string(),
            ));
        }
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let tls = build_tls_config(node, &["tuic"]);
        let raw_cred = node.credential_ref.as_deref().unwrap_or("");
        let (uuid, pw) = if let Some(u) = node.transport_options.get("uuid") {
            (parse_uuid(u).unwrap_or([0u8; 16]), raw_cred)
        } else if let Some((u, p)) = raw_cred.split_once(':') {
            (parse_uuid(u).unwrap_or([0u8; 16]), p)
        } else {
            ([0u8; 16], raw_cred)
        };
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
        d.tags = vec![
            "l3_tunnel".into(),
            "amnezia_wg_ready".into(),
            "boringtun".into(),
        ];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(WireGuardOutbound::from_node(node)?))
    }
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
