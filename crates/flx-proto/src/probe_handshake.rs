//! Protocol-aware TCP / TLS / QUIC handshake latency execution helpers for `crate::probe`.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_core::{OutboundNode, OutboundProtocol, ProbeLatency};
use rustls::pki_types::ServerName;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;

use crate::builder::{build_tls_config, is_reality_node};
use crate::quic_util::build_quic_client_config;
use crate::transport::{build_tls_client_config, connect_tcp_direct};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProbeTransportMode {
    QuicTls,
    TcpTls,
    TcpPlain,
}

pub(crate) fn classify_probe_mode(node: &OutboundNode) -> ProbeTransportMode {
    match node.protocol {
        OutboundProtocol::Hysteria2 | OutboundProtocol::Tuic => ProbeTransportMode::QuicTls,
        OutboundProtocol::AnyTls | OutboundProtocol::Trojan | OutboundProtocol::NaiveProxy => {
            ProbeTransportMode::TcpTls
        }
        _ => {
            let opts = &node.transport_options;
            let tls_flag = opts.get("tls").is_some_and(|v| {
                let s = v.trim();
                s.eq_ignore_ascii_case("true") || s == "1" || s.eq_ignore_ascii_case("yes")
            });
            let sec_tls = opts
                .get("security")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("tls"));
            if tls_flag || sec_tls || is_reality_node(opts) {
                ProbeTransportMode::TcpTls
            } else {
                ProbeTransportMode::TcpPlain
            }
        }
    }
}

pub(crate) async fn execute_probe_handshake(
    node: &OutboundNode,
    target: SocketAddr,
    probe_timeout: Duration,
    bind_v4: Option<Ipv4Addr>,
) -> ProbeLatency {
    match classify_probe_mode(node) {
        ProbeTransportMode::QuicTls => {
            probe_quic_handshake(node, target, probe_timeout, bind_v4).await
        }
        ProbeTransportMode::TcpTls => {
            probe_tls_handshake(node, target, probe_timeout, bind_v4).await
        }
        ProbeTransportMode::TcpPlain => probe_tcp_connect(target, probe_timeout, bind_v4).await,
    }
}

async fn probe_tcp_connect(
    target: SocketAddr,
    probe_timeout: Duration,
    bind_v4: Option<Ipv4Addr>,
) -> ProbeLatency {
    let started = Instant::now();
    match timeout(probe_timeout, connect_tcp_direct(target, bind_v4)).await {
        Ok(Ok(stream)) => {
            drop(stream);
            ProbeLatency::from_elapsed(started.elapsed())
        }
        Ok(Err(_)) => ProbeLatency::Unreachable,
        Err(_) => ProbeLatency::Timeout,
    }
}

async fn probe_tls_handshake(
    node: &OutboundNode,
    target: SocketAddr,
    probe_timeout: Duration,
    bind_v4: Option<Ipv4Addr>,
) -> ProbeLatency {
    let tls_cfg = build_tls_config(node, &[]);
    let Ok(client_cfg) = build_tls_client_config(&tls_cfg) else {
        return ProbeLatency::Unreachable;
    };
    let sni_str = tls_cfg
        .reality
        .as_ref()
        .map(|r| r.server_name.as_str())
        .unwrap_or(tls_cfg.sni.as_str());
    let Ok(server_name) = ServerName::try_from(sni_str.to_string()) else {
        return ProbeLatency::Unreachable;
    };
    let connector = TlsConnector::from(Arc::new(client_cfg));
    let started = Instant::now();
    let work = async {
        let tcp = connect_tcp_direct(target, bind_v4).await.ok()?;
        let tls = connector.connect(server_name, tcp).await.ok()?;
        drop(tls);
        Some(started.elapsed())
    };
    match timeout(probe_timeout, work).await {
        Ok(Some(elapsed)) => ProbeLatency::from_elapsed(elapsed),
        Ok(None) => ProbeLatency::Unreachable,
        Err(_) => ProbeLatency::Timeout,
    }
}

async fn probe_quic_handshake(
    node: &OutboundNode,
    target: SocketAddr,
    probe_timeout: Duration,
    bind_v4: Option<Ipv4Addr>,
) -> ProbeLatency {
    let tls_cfg = build_tls_config(node, &["h3"]);
    let Ok(client_cfg) = build_quic_client_config(&tls_cfg) else {
        return ProbeLatency::Unreachable;
    };
    let sni = if tls_cfg.sni.parse::<IpAddr>().is_ok() || tls_cfg.sni.trim().is_empty() {
        "localhost"
    } else {
        tls_cfg.sni.as_str()
    };
    let bind_addr: SocketAddr = if target.is_ipv6() {
        ([0u16; 8], 0).into()
    } else if let Some(local_v4) = bind_v4 {
        SocketAddr::new(IpAddr::V4(local_v4), 0)
    } else {
        ([0, 0, 0, 0], 0).into()
    };
    let Ok(mut endpoint) = quinn::Endpoint::client(bind_addr) else {
        return ProbeLatency::Unreachable;
    };
    endpoint.set_default_client_config(client_cfg);

    let started = Instant::now();
    let work = async {
        let connecting = endpoint.connect(target, sni).ok()?;
        let conn = connecting.await.ok()?;
        conn.close(0u32.into(), b"probe");
        Some(started.elapsed())
    };
    let outcome = match timeout(probe_timeout, work).await {
        Ok(Some(elapsed)) => ProbeLatency::from_elapsed(elapsed),
        Ok(None) => ProbeLatency::Unreachable,
        Err(_) => ProbeLatency::Timeout,
    };
    endpoint.close(0u32.into(), b"done");
    outcome
}
