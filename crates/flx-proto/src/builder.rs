use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::outbound::TcpTransport;
use flx_core::subscription::normalize::{
    MAX_CONNECT_TIMEOUT_MS, MIN_CONNECT_TIMEOUT_MS, PortRange, normalize_alpn_str,
    parse_bounded_timeout_ms, parse_port_ranges,
};
use flx_core::{Outbound, OutboundNode, Transport};

use crate::registry::global_dialer_registry;
use crate::transport::{
    GrpcTransport, HttpUpgradeTransport, RealityParams, RealityTransport, TlsConfig,
    TlsFragmentConfig, TlsFragmentTransport, TlsTransport, WebSocketTransport, XhttpTransport,
    parse_ech_config_list_base64,
};

/// Build an executable `Outbound` for any `OutboundNode` via the extensible `DialerRegistry`.
///
/// Honors domain resolution for QUIC/WireGuard protocols (`Hysteria2`, `Tuic`, `WireGuard`),
/// real multiplexed `AnyTlsOutbound` pooling, VMess AEAD, and full composable `transport_options`
/// pipelines (`tls`, `reality`, `tls_fragment`, `ech`, `ws`+`ed`+headers, `httpupgrade`, `grpc`, `xhttp`).
pub fn build_proto_outbound(node: &OutboundNode) -> Arc<dyn Outbound> {
    global_dialer_registry().build_outbound(node)
}

/// Compose orthogonal transport stack:
/// `TCP -> [TlsFragment] -> [REALITY | TLS] -> [WS | HTTPUpgrade | gRPC | XHTTP]`.
pub fn build_stream_transport(node: &OutboundNode, default_tls: bool) -> Arc<dyn Transport> {
    let opts = &node.transport_options;
    let mut transport: Arc<dyn Transport> = Arc::new(TcpTransport);

    if let Some(frag_cfg) = parse_tls_fragment_config(opts) {
        transport = Arc::new(TlsFragmentTransport::new(transport, frag_cfg));
    }

    let wants_reality = is_reality_node(opts);
    let wants_tls = default_tls
        || is_truthy(opts.get("tls"))
        || opts
            .get("security")
            .is_some_and(|v| v.eq_ignore_ascii_case("tls"));

    if wants_reality {
        let params = extract_reality_params(node);
        transport = Arc::new(RealityTransport::new(transport, params));
    } else if wants_tls {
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
        .or_else(|| opts.get("servername"))
        .cloned()
        .unwrap_or_else(|| node.server.clone());
    let custom_headers = extract_custom_headers(opts);

    if is_truthy(opts.get("ws")) || matches!(network.as_deref(), Some("ws" | "websocket")) {
        let path = opts
            .get("ws_path")
            .or_else(|| opts.get("path"))
            .cloned()
            .unwrap_or_else(|| "/".to_string());
        let mut ws = WebSocketTransport::new(transport, host, path).with_headers(custom_headers);
        if let Some(ed) = parse_usize_any(
            opts,
            &[
                "ws_max_early_data",
                "max_early_data",
                "max-early-data",
                "ed",
            ],
        ) {
            let hdr_name = opts
                .get("ws_early_data_header_name")
                .or_else(|| opts.get("early_data_header_name"))
                .or_else(|| opts.get("early-data-header-name"))
                .cloned();
            ws = ws.with_early_data(ed, hdr_name);
        }
        transport = Arc::new(ws);
    } else if is_truthy(opts.get("http_upgrade"))
        || is_truthy(opts.get("httpupgrade"))
        || matches!(network.as_deref(), Some("httpupgrade" | "http_upgrade"))
    {
        let path = opts
            .get("http_upgrade_path")
            .or_else(|| opts.get("httpupgrade_path"))
            .or_else(|| opts.get("path"))
            .cloned()
            .unwrap_or_else(|| "/".to_string());
        transport =
            Arc::new(HttpUpgradeTransport::new(transport, host, path).with_headers(custom_headers));
    } else if is_truthy(opts.get("grpc")) || matches!(network.as_deref(), Some("grpc")) {
        let service_name = opts
            .get("serviceName")
            .or_else(|| opts.get("grpc_service_name"))
            .or_else(|| opts.get("grpc-service-name"))
            .or_else(|| opts.get("service_name"))
            .or_else(|| opts.get("path"))
            .cloned()
            .unwrap_or_else(|| "GunService".to_string());
        transport = Arc::new(
            GrpcTransport::new(transport, host, service_name).with_headers(custom_headers),
        );
    } else if is_truthy(opts.get("xhttp"))
        || matches!(network.as_deref(), Some("xhttp" | "splithttp"))
    {
        let path = opts
            .get("xhttp_path")
            .or_else(|| opts.get("path"))
            .cloned()
            .unwrap_or_else(|| "/".to_string());
        let mode = opts
            .get("xhttp_mode")
            .or_else(|| opts.get("mode"))
            .cloned()
            .unwrap_or_else(|| "stream-one".to_string());
        transport =
            Arc::new(XhttpTransport::new(transport, host, path, mode).with_headers(custom_headers));
    }

    transport
}

pub(crate) fn is_reality_node(opts: &BTreeMap<String, String>) -> bool {
    is_truthy(opts.get("reality"))
        || opts
            .get("security")
            .is_some_and(|v| v.eq_ignore_ascii_case("reality"))
        || opts.contains_key("reality_public_key")
        || opts.contains_key("pbk")
}

pub(crate) fn extract_reality_params(node: &OutboundNode) -> RealityParams {
    let opts = &node.transport_options;
    let sni = resolve_sni(node);
    let pbk = opts
        .get("reality_public_key")
        .or_else(|| opts.get("pbk"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let sid = opts
        .get("reality_short_id")
        .or_else(|| opts.get("sid"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let fp = opts
        .get("fp")
        .or_else(|| opts.get("client-fingerprint"))
        .or_else(|| opts.get("client_fingerprint"))
        .or_else(|| opts.get("fingerprint"))
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "chrome".to_string());
    RealityParams {
        public_key: pbk,
        short_id: sid,
        server_name: sni,
        fingerprint: fp,
    }
}

fn resolve_sni(node: &OutboundNode) -> String {
    let opts = &node.transport_options;
    opts.get("sni")
        .or_else(|| opts.get("servername"))
        .or_else(|| opts.get("server_name"))
        .or_else(|| opts.get("peer"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if node.server.trim().is_empty() {
                "localhost".to_string()
            } else {
                node.server.trim().to_string()
            }
        })
}

/// Extract canonical `dialer_proxy` chain target from an `OutboundNode` across Clash/Sing-box/Surge keys.
pub fn normalized_dialer_proxy(node: &OutboundNode) -> Option<String> {
    let opts = &node.transport_options;
    [
        "dialer_proxy",
        "dialer-proxy",
        "detour",
        "underlying-proxy",
        "underlying_proxy",
    ]
    .iter()
    .find_map(|k| opts.get(*k))
    .map(|v| v.trim())
    .filter(|v| !v.is_empty())
    .map(String::from)
}

/// Extract validated port hopping ranges (`1..=65535`) from an `OutboundNode` (`port_ranges` / `ports` / `mport`).
pub fn normalized_port_ranges(node: &OutboundNode) -> Vec<PortRange> {
    let opts = &node.transport_options;
    ["port_ranges", "ports", "mport"]
        .iter()
        .find_map(|k| opts.get(*k))
        .map(|raw| parse_port_ranges(raw))
        .unwrap_or_default()
}

/// Extract bounded connect timeout (`100ms..=60s`) from an `OutboundNode`.
pub fn normalized_connect_timeout(node: &OutboundNode) -> Option<Duration> {
    let opts = &node.transport_options;
    if let Some(ms) = opts
        .get("connect_timeout_ms")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&v| v > 0)
    {
        return Some(Duration::from_millis(
            ms.clamp(MIN_CONNECT_TIMEOUT_MS, MAX_CONNECT_TIMEOUT_MS),
        ));
    }
    ["connect_timeout", "connect-timeout", "timeout"]
        .iter()
        .find_map(|k| opts.get(*k))
        .and_then(|raw| {
            parse_bounded_timeout_ms(raw, MIN_CONNECT_TIMEOUT_MS, MAX_CONNECT_TIMEOUT_MS)
        })
        .map(Duration::from_millis)
}

pub(crate) fn build_tls_config(node: &OutboundNode, default_alpn: &[&str]) -> TlsConfig {
    let opts = &node.transport_options;
    let sni = resolve_sni(node);
    let mut tls = TlsConfig::new(sni);

    if let Some(clean_alpn) = opts.get("alpn").and_then(|raw| normalize_alpn_str(raw)) {
        let parsed: Vec<Vec<u8>> = clean_alpn
            .split(',')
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

    let has_reality = is_reality_node(opts);
    let mut resolved_pin: Option<String> = None;
    let mut pin_conflict = false;
    for key in [
        "cert_sha256_pin",
        "pin_sha256",
        "pin-sha256",
        "pinSHA256",
        "tls_fingerprint",
    ] {
        if let Some(val) = opts.get(key).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            match &resolved_pin {
                None => resolved_pin = Some(val.to_string()),
                Some(prev) if !prev.eq_ignore_ascii_case(val) => pin_conflict = true,
                Some(_) => {}
            }
        }
    }
    if pin_conflict {
        tls = tls.with_cert_sha256_pin("conflicting_cert_sha256_pin");
    } else if let Some(pin) = resolved_pin.or_else(|| {
        (!has_reality)
            .then(|| opts.get("fingerprint").cloned())
            .flatten()
    }) {
        tls = tls.with_cert_sha256_pin(pin);
    }

    if has_reality {
        tls = tls.with_reality(extract_reality_params(node));
    }

    if let Some(ech_b64) = opts.get("ech")
        && let Ok(list) = parse_ech_config_list_base64(ech_b64)
    {
        tls = tls.with_ech_config_list(list);
    }

    tls
}

fn extract_custom_headers(opts: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    for (k, v) in opts {
        if let Some(name) = k
            .strip_prefix("ws_header_")
            .or_else(|| k.strip_prefix("header_"))
            .or_else(|| k.strip_prefix("http_header_"))
            && !name.is_empty()
        {
            headers.push((name.to_string(), v.clone()));
        }
    }
    headers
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

fn parse_usize_any(opts: &BTreeMap<String, String>, keys: &[&str]) -> Option<usize> {
    keys.iter().find_map(|k| parse_usize_opt(opts, k))
}
