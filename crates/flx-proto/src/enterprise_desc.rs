//! P2 strongly-typed protocol descriptors and share URI parsers.
//!
//! Covers SSH Tunnel (`direct-tcpip`), Snell, NaiveProxy, Mieru, and TrustTunnel.

use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};

use flx_core::config::uri::split_host_port;
use flx_core::{OutboundNode, OutboundProtocol};
use serde::{Deserialize, Serialize};

/// Strongly-typed P2 protocol descriptors (`SSH direct-tcpip`, `Snell`, `NaiveProxy`, `Mieru`, `TrustTunnel`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "protocol", rename_all = "snake_case")]
pub enum EnterpriseProtocolDescriptor {
    SshDirectTcpip {
        server: String,
        port: u16,
        username: String,
        host_key_fingerprint: Option<String>,
    },
    Snell {
        server: String,
        port: u16,
        psk: String,
        version: u8,
        obfs: Option<String>,
    },
    NaiveProxy {
        server: String,
        port: u16,
        scheme: String,
        username: Option<String>,
        password: Option<String>,
    },
    Mieru {
        server: String,
        port: u16,
        username: String,
        transport: String,
        multiplexing: String,
    },
    TrustTunnel {
        server: String,
        port: u16,
        alpn: String,
        sni: Option<String>,
        credential_ref: Option<String>,
    },
}

impl EnterpriseProtocolDescriptor {
    /// Convert a typed P2 descriptor into a unified `flx_core::OutboundNode`.
    pub fn to_outbound_node(&self, name: impl Into<String>) -> OutboundNode {
        let mut opts = BTreeMap::new();
        match self {
            Self::SshDirectTcpip {
                server,
                port,
                username,
                host_key_fingerprint,
            } => {
                opts.insert("channel".into(), "direct-tcpip".into());
                opts.insert("username".into(), username.clone());
                if let Some(fp) = host_key_fingerprint {
                    opts.insert("host_key_fingerprint".into(), fp.clone());
                }
                OutboundNode {
                    name: name.into(),
                    protocol: OutboundProtocol::Ssh,
                    server: server.clone(),
                    port: *port,
                    credential_ref: None,
                    transport_options: opts,
                }
            }
            Self::Snell {
                server,
                port,
                psk,
                version,
                obfs,
            } => {
                opts.insert("version".into(), version.to_string());
                if let Some(o) = obfs {
                    opts.insert("obfs".into(), o.clone());
                }
                OutboundNode {
                    name: name.into(),
                    protocol: OutboundProtocol::Snell,
                    server: server.clone(),
                    port: *port,
                    credential_ref: Some(psk.clone()),
                    transport_options: opts,
                }
            }
            Self::NaiveProxy {
                server,
                port,
                scheme,
                username,
                password,
            } => {
                opts.insert("scheme".into(), scheme.clone());
                if let Some(u) = username {
                    opts.insert("username".into(), u.clone());
                }
                OutboundNode {
                    name: name.into(),
                    protocol: OutboundProtocol::NaiveProxy,
                    server: server.clone(),
                    port: *port,
                    credential_ref: password.clone(),
                    transport_options: opts,
                }
            }
            Self::Mieru {
                server,
                port,
                username,
                transport,
                multiplexing,
            } => {
                opts.insert("username".into(), username.clone());
                opts.insert("transport".into(), transport.clone());
                opts.insert("multiplexing".into(), multiplexing.clone());
                OutboundNode {
                    name: name.into(),
                    protocol: OutboundProtocol::Mieru,
                    server: server.clone(),
                    port: *port,
                    credential_ref: None,
                    transport_options: opts,
                }
            }
            Self::TrustTunnel {
                server,
                port,
                alpn,
                sni,
                credential_ref,
            } => {
                opts.insert("alpn".into(), alpn.clone());
                if let Some(s) = sni {
                    opts.insert("sni".into(), s.clone());
                }
                OutboundNode {
                    name: name.into(),
                    protocol: OutboundProtocol::TrustTunnel,
                    server: server.clone(),
                    port: *port,
                    credential_ref: credential_ref.clone(),
                    transport_options: opts,
                }
            }
        }
    }
}

/// Parse P2 enterprise share URIs (`ssh://`, `snell://`, `naive+https://`, `naive+quic://`, `mieru://`, `trusttunnel://`).
pub fn parse_enterprise_uri(uri: &str) -> Result<(String, EnterpriseProtocolDescriptor), Error> {
    let trimmed = uri.trim();
    let (scheme, rest) = trimmed
        .split_once("://")
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "missing scheme:// in URI"))?;
    let (without_frag, frag) = match rest.split_once('#') {
        Some((l, r)) => (l, Some(r)),
        None => (rest, None),
    };
    let (authority, query_str) = match without_frag.split_once('?') {
        Some((a, q)) => (a, q),
        None => (without_frag, ""),
    };
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, authority),
    };
    let query = parse_query(query_str);
    let default_port = match scheme.to_ascii_lowercase().as_str() {
        "ssh" => 22,
        _ => 443,
    };
    let (server, port) = split_host_port(hostport, default_port)
        .map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
    let name = frag
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("{scheme}-{server}"));

    let desc = match scheme.to_ascii_lowercase().as_str() {
        "ssh" => EnterpriseProtocolDescriptor::SshDirectTcpip {
            server,
            port,
            username: userinfo.unwrap_or("root").to_string(),
            host_key_fingerprint: query.get("fp").cloned(),
        },
        "snell" => EnterpriseProtocolDescriptor::Snell {
            server,
            port,
            psk: userinfo.unwrap_or("").to_string(),
            version: query.get("v").and_then(|v| v.parse().ok()).unwrap_or(4),
            obfs: query.get("obfs").cloned(),
        },
        "naive+https" | "naive+quic" => {
            let (u, p) = match userinfo.and_then(|ui| ui.split_once(':')) {
                Some((user, pass)) => (Some(user.to_string()), Some(pass.to_string())),
                None => (userinfo.map(String::from), None),
            };
            EnterpriseProtocolDescriptor::NaiveProxy {
                server,
                port,
                scheme: scheme.to_ascii_lowercase(),
                username: u,
                password: p,
            }
        }
        "mieru" => EnterpriseProtocolDescriptor::Mieru {
            server,
            port,
            username: userinfo.unwrap_or("user").to_string(),
            transport: query
                .get("transport")
                .cloned()
                .unwrap_or_else(|| "TCP".into()),
            multiplexing: query
                .get("mux")
                .cloned()
                .unwrap_or_else(|| "MULTIPLEXING_LOW".into()),
        },
        "trusttunnel" => EnterpriseProtocolDescriptor::TrustTunnel {
            server,
            port,
            alpn: query.get("alpn").cloned().unwrap_or_else(|| "h3".into()),
            sni: query.get("sni").cloned(),
            credential_ref: userinfo.map(String::from),
        },
        other => {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("unsupported enterprise URI scheme '{other}'"),
            ));
        }
    };
    Ok((name, desc))
}

fn parse_query(q: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && !k.is_empty()
        {
            map.insert(k.to_ascii_lowercase(), v.to_string());
        }
    }
    map
}
