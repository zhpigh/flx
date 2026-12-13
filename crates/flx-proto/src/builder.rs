use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::outbound::TcpTransport;
use flx_core::{Outbound, OutboundNode, OutboundProtocol, TargetAddr, Transport, build_outbound};

use crate::aead::AeadCipher;
use crate::hysteria2::{BrutalConfig, Hysteria2Outbound};
use crate::ss::ShadowsocksOutbound;
use crate::ss2022::{Ss2022Cipher, Ss2022Outbound};
use crate::transport::{
    HttpUpgradeTransport, RealityParams, TlsConfig, TlsFragmentConfig, TlsFragmentTransport,
    TlsTransport, WebSocketTransport, XhttpTransport, parse_ech_config_list_base64,
};
use crate::trojan::TrojanOutbound;
use crate::tuic::TuicOutbound;
use crate::vless::{VlessOutbound, parse_uuid};
use crate::wg_outbound::WireGuardOutbound;

/// Build an executable `Outbound` for any `OutboundNode`, upgrading P0 protocols via `flx-proto`.
///
/// Honors domain resolution for QUIC/WireGuard protocols (`Hysteria2`, `Tuic`, `WireGuard`) and
/// wires full `transport_options` pipelines (`tls`, `sni`, `alpn`, `ws`, `ws_path`, `http_upgrade`,
/// `xhttp`, `flow`, `tls_fragment`, `ech`, `reality`).
pub fn build_proto_outbound(node: &OutboundNode) -> Arc<dyn Outbound> {
    let target = TargetAddr::Domain(node.server.clone(), node.port);
    match node.protocol {
        OutboundProtocol::Shadowsocks => {
            let cipher = node
                .transport_options
                .get("cipher")
                .and_then(|c| AeadCipher::parse_ss(c))
                .unwrap_or(AeadCipher::Aes256Gcm);
            let pw = node.credential_ref.as_deref().unwrap_or("");
            let transport = build_stream_transport(node, false);
            Arc::new(ShadowsocksOutbound::with_transport(
                node.name.clone(),
                target,
                cipher,
                pw,
                transport,
            ))
        }
        OutboundProtocol::Shadowsocks2022 => {
            let cipher = node
                .transport_options
                .get("cipher")
                .and_then(|c| Ss2022Cipher::parse(c))
                .unwrap_or(Ss2022Cipher::Blake3Aes128Gcm);
            let psk = node
                .credential_ref
                .as_deref()
                .and_then(|s| STANDARD.decode(s).ok())
                .filter(|b| b.len() == cipher.key_len())
                .unwrap_or_else(|| vec![0u8; cipher.key_len()]);
            match Ss2022Outbound::new(node.name.clone(), target, cipher, psk) {
                Ok(out) => Arc::new(out),
                Err(_) => build_outbound(node),
            }
        }
        OutboundProtocol::Trojan => {
            let pw = node.credential_ref.as_deref().unwrap_or("");
            let transport = build_stream_transport(node, true);
            Arc::new(TrojanOutbound::with_transport(
                node.name.clone(),
                target,
                pw,
                transport,
            ))
        }
        OutboundProtocol::Vless => {
            let uuid = node
                .credential_ref
                .as_deref()
                .and_then(|u| parse_uuid(u).ok())
                .unwrap_or([0u8; 16]);
            let flow = node
                .transport_options
                .get("flow")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let transport = build_stream_transport(node, false);
            Arc::new(VlessOutbound::with_transport(
                node.name.clone(),
                target,
                uuid,
                flow,
                transport,
            ))
        }
        OutboundProtocol::Hysteria2 => {
            let tls = build_tls_config(node, &["h3"]);
            let pw = node.credential_ref.as_deref().unwrap_or("");
            let mut brutal = BrutalConfig::default();
            if let Some(up) = parse_u64_opt(&node.transport_options, "up_mbps") {
                brutal.tx_bps = up.saturating_mul(1_000_000);
            }
            if let Some(down) = parse_u64_opt(&node.transport_options, "down_mbps") {
                brutal.rx_bps = down.saturating_mul(1_000_000);
            }
            Arc::new(Hysteria2Outbound::with_target(
                node.name.clone(),
                target,
                pw,
                brutal,
                tls,
            ))
        }
        OutboundProtocol::Tuic => {
            let tls = build_tls_config(node, &["tuic"]);
            let uuid = node
                .transport_options
                .get("uuid")
                .and_then(|u| parse_uuid(u).ok())
                .unwrap_or([0u8; 16]);
            let pw = node.credential_ref.as_deref().unwrap_or("");
            Arc::new(TuicOutbound::with_target(
                node.name.clone(),
                target,
                uuid,
                pw,
                tls,
            ))
        }
        OutboundProtocol::WireGuard => {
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
            Arc::new(WireGuardOutbound::new(
                node.name.clone(),
                target,
                local_private,
                peer_public,
                psk,
                None,
            ))
        }
        _ => build_outbound(node),
    }
}

/// Compose orthogonal transport stack: TCP -> [TlsFragment] -> [TLS/Reality] -> [WS | HTTPUpgrade | XHTTP].
pub fn build_stream_transport(node: &OutboundNode, default_tls: bool) -> Arc<dyn Transport> {
    let opts = &node.transport_options;
    let mut transport: Arc<dyn Transport> = Arc::new(TcpTransport);

    if let Some(frag_cfg) = parse_tls_fragment_config(opts) {
        transport = Arc::new(TlsFragmentTransport::new(transport, frag_cfg));
    }

    let wants_tls = default_tls
        || is_truthy(opts.get("tls"))
        || opts
            .get("security")
            .is_some_and(|v| v.eq_ignore_ascii_case("tls") || v.eq_ignore_ascii_case("reality"))
        || opts.contains_key("reality_public_key")
        || opts.contains_key("pbk");

    if wants_tls {
        let tls_cfg = build_tls_config(node, &[]);
        transport = Arc::new(TlsTransport::new(transport, tls_cfg));
    }

    let network = opts
        .get("network")
        .or_else(|| opts.get("type"))
        .map(|s| s.trim().to_ascii_lowercase());
    let host = opts
        .get("ws_host")
        .or_else(|| opts.get("host"))
        .or_else(|| opts.get("sni"))
        .cloned()
        .unwrap_or_else(|| node.server.clone());

    if is_truthy(opts.get("ws")) || matches!(network.as_deref(), Some("ws" | "websocket")) {
        let path = opts
            .get("ws_path")
            .or_else(|| opts.get("path"))
            .cloned()
            .unwrap_or_else(|| "/".to_string());
        transport = Arc::new(WebSocketTransport::new(transport, host, path));
    } else if is_truthy(opts.get("http_upgrade"))
        || is_truthy(opts.get("httpupgrade"))
        || matches!(network.as_deref(), Some("httpupgrade" | "http_upgrade"))
    {
        let path = opts
            .get("http_upgrade_path")
            .or_else(|| opts.get("path"))
            .cloned()
            .unwrap_or_else(|| "/".to_string());
        transport = Arc::new(HttpUpgradeTransport::new(transport, host, path));
    } else if is_truthy(opts.get("xhttp")) || matches!(network.as_deref(), Some("xhttp")) {
        let path = opts
            .get("xhttp_path")
            .or_else(|| opts.get("path"))
            .cloned()
            .unwrap_or_else(|| "/".to_string());
        let mode = opts
            .get("xhttp_mode")
            .cloned()
            .unwrap_or_else(|| "stream-one".to_string());
        transport = Arc::new(XhttpTransport::new(transport, host, path, mode));
    }

    transport
}

fn build_tls_config(node: &OutboundNode, default_alpn: &[&str]) -> TlsConfig {
    let opts = &node.transport_options;
    let sni = opts
        .get("sni")
        .or_else(|| opts.get("server_name"))
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if node.server.is_empty() {
                "localhost".to_string()
            } else {
                node.server.clone()
            }
        });
    let mut tls = TlsConfig::new(sni.clone());

    if let Some(raw_alpn) = opts.get("alpn") {
        let parsed: Vec<Vec<u8>> = raw_alpn
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.as_bytes().to_vec())
            .collect();
        if !parsed.is_empty() {
            tls = tls.with_alpn(parsed);
        }
    } else if !default_alpn.is_empty() {
        tls = tls.with_alpn(default_alpn.iter().map(|s| s.as_bytes().to_vec()).collect());
    }

    if is_truthy(opts.get("insecure"))
        || is_truthy(opts.get("allow_insecure"))
        || is_truthy(opts.get("skip_cert_verify"))
    {
        tls = tls.with_insecure_skip_verify(true);
    }

    if let Some(cert_b64) = opts.get("root_cert_der_b64")
        && let Ok(der) = STANDARD.decode(cert_b64.trim())
    {
        tls = tls.with_root_cert_der(der);
    }

    if let Some(pbk) = opts.get("reality_public_key").or_else(|| opts.get("pbk")) {
        let sid = opts
            .get("reality_short_id")
            .or_else(|| opts.get("sid"))
            .cloned()
            .unwrap_or_default();
        let fp = opts
            .get("fingerprint")
            .or_else(|| opts.get("fp"))
            .cloned()
            .unwrap_or_else(|| "chrome".to_string());
        tls = tls.with_reality(RealityParams {
            public_key: pbk.clone(),
            short_id: sid,
            server_name: sni,
            fingerprint: fp,
        });
    }

    if let Some(ech_b64) = opts.get("ech")
        && let Ok(list) = parse_ech_config_list_base64(ech_b64)
    {
        tls = tls.with_ech_config_list(list);
    }

    tls
}

fn parse_tls_fragment_config(opts: &BTreeMap<String, String>) -> Option<TlsFragmentConfig> {
    if let Some(spec) = opts.get("tls_fragment") {
        return TlsFragmentConfig::parse_spec(spec);
    }
    let min = parse_usize_opt(opts, "tls_fragment_min");
    let max = parse_usize_opt(opts, "tls_fragment_max");
    let delay = parse_u64_opt(opts, "tls_fragment_delay_ms");
    if min.is_some() || max.is_some() || delay.is_some() {
        let def = TlsFragmentConfig::default();
        return Some(TlsFragmentConfig::new(
            min.unwrap_or(def.min_bytes),
            max.unwrap_or(def.max_bytes),
            delay.unwrap_or(def.delay_ms),
        ));
    }
    None
}

fn is_truthy(val: Option<&String>) -> bool {
    val.is_some_and(|s| {
        let v = s.trim();
        v.eq_ignore_ascii_case("true")
            || v == "1"
            || v.eq_ignore_ascii_case("yes")
            || v.eq_ignore_ascii_case("on")
    })
}

fn parse_u64_opt(opts: &BTreeMap<String, String>, key: &str) -> Option<u64> {
    opts.get(key).and_then(|v| v.trim().parse::<u64>().ok())
}

fn parse_usize_opt(opts: &BTreeMap<String, String>, key: &str) -> Option<usize> {
    opts.get(key).and_then(|v| v.trim().parse::<usize>().ok())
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
