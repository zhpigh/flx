use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::outbound::TcpTransport;
use flx_core::{Outbound, OutboundNode, Transport};

use crate::registry::global_dialer_registry;
use crate::transport::{
    HttpUpgradeTransport, RealityParams, TlsConfig, TlsFragmentConfig, TlsFragmentTransport,
    TlsTransport, WebSocketTransport, XhttpTransport, parse_ech_config_list_base64,
};

/// Build an executable `Outbound` for any `OutboundNode` via the extensible `DialerRegistry`.
///
/// Honors domain resolution for QUIC/WireGuard protocols (`Hysteria2`, `Tuic`, `WireGuard`),
/// real multiplexed `AnyTlsOutbound` pooling, and full `transport_options` pipelines (`tls`,
/// `sni`, `alpn`, `ws`, `ws_path`, `http_upgrade`, `xhttp`, `flow`, `tls_fragment`, `ech`, `reality`).
pub fn build_proto_outbound(node: &OutboundNode) -> Arc<dyn Outbound> {
    global_dialer_registry().build_outbound(node)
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
        transport = Arc::new(TlsTransport::new(transport, tls_cfg).with_global_bootstrap_dns());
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

pub(crate) fn build_tls_config(node: &OutboundNode, default_alpn: &[&str]) -> TlsConfig {
    let opts = &node.transport_options;
    let sni = opts
        .get("sni")
        .or_else(|| opts.get("servername"))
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
        || is_truthy(opts.get("skip-cert-verify"))
    {
        tls = tls.with_insecure_skip_verify(true);
    }

    if let Some(cert_b64) = opts.get("root_cert_der_b64")
        && let Ok(der) = STANDARD.decode(cert_b64.trim())
    {
        tls = tls.with_root_cert_der(der);
    }

    let has_reality = opts.contains_key("reality_public_key") || opts.contains_key("pbk");
    if let Some(pin) = opts
        .get("cert_sha256_pin")
        .or_else(|| opts.get("pin_sha256"))
        .or_else(|| opts.get("pin-sha256"))
        .or_else(|| opts.get("pinSHA256"))
        .or_else(|| opts.get("tls_fingerprint"))
        .or_else(|| (!has_reality).then(|| opts.get("fingerprint")).flatten())
    {
        tls = tls.with_cert_sha256_pin(pin.clone());
    }

    if let Some(pbk) = opts.get("reality_public_key").or_else(|| opts.get("pbk")) {
        let sid = opts
            .get("reality_short_id")
            .or_else(|| opts.get("sid"))
            .cloned()
            .unwrap_or_default();
        let fp = opts
            .get("fingerprint")
            .or_else(|| opts.get("client-fingerprint"))
            .or_else(|| opts.get("client_fingerprint"))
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
