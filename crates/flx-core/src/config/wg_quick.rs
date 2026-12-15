use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::config::legacy::{ImportReport, MAX_IMPORT_PAYLOAD_BYTES};
use crate::config::uri::split_host_port;
pub use crate::config::wg_amnezia::WgAmneziaOpts;
use crate::config::{ConfigError, OutboundNode, OutboundProtocol};

/// Parsed `[Interface]` section of a standard WireGuard / AmneziaWG `wg-quick .conf` file.
/// Custom `Debug` strictly redacts `PrivateKey`.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WgQuickInterface {
    pub has_private_key: bool,
    pub private_key_ref: String,
    #[serde(skip)]
    private_key_secret: Option<String>,
    pub addresses: Vec<String>,
    pub dns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtu: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_port: Option<u16>,
    #[serde(default, skip_serializing_if = "WgAmneziaOpts::is_empty")]
    pub amnezia: WgAmneziaOpts,
}

impl fmt::Debug for WgQuickInterface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WgQuickInterface")
            .field("has_private_key", &self.has_private_key)
            .field("private_key_ref", &self.private_key_ref)
            .field(
                "private_key_secret",
                &self.private_key_secret.as_ref().map(|_| "[REDACTED]"),
            )
            .field("addresses", &self.addresses)
            .field("dns", &self.dns)
            .field("mtu", &self.mtu)
            .field("listen_port", &self.listen_port)
            .field("amnezia", &self.amnezia)
            .finish()
    }
}

/// Parsed `[Peer]` section of a standard WireGuard `wg-quick .conf` file (redacts `PresharedKey`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WgQuickPeer {
    pub public_key: String,
    pub has_preshared_key: bool,
    #[serde(skip)]
    preshared_key_secret: Option<String>,
    pub allowed_ips: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent_keepalive: Option<u16>,
    pub is_exit_peer: bool,
}

impl fmt::Debug for WgQuickPeer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WgQuickPeer")
            .field("public_key", &self.public_key)
            .field("has_preshared_key", &self.has_preshared_key)
            .field(
                "preshared_key_secret",
                &self.preshared_key_secret.as_ref().map(|_| "[REDACTED]"),
            )
            .field("allowed_ips", &self.allowed_ips)
            .field("endpoint_host", &self.endpoint_host)
            .field("endpoint_port", &self.endpoint_port)
            .field("persistent_keepalive", &self.persistent_keepalive)
            .field("is_exit_peer", &self.is_exit_peer)
            .finish()
    }
}

/// Complete lossless `wg-quick .conf` profile usable both as VPN exit outbounds and `flx-mesh` peers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WgQuickConfig {
    pub interface: WgQuickInterface,
    pub peers: Vec<WgQuickPeer>,
}

impl WgQuickConfig {
    /// Convert parsed `[Peer]` entries into directly dialable `flx-core` `OutboundNode`s.
    pub fn to_outbound_nodes(&self) -> Vec<OutboundNode> {
        let mut nodes = Vec::with_capacity(self.peers.len());
        for (idx, peer) in self.peers.iter().enumerate() {
            let server = peer
                .endpoint_host
                .clone()
                .unwrap_or_else(|| "mesh.peer.local".to_string());
            let port = peer.endpoint_port.unwrap_or(51820);
            let mut opts = BTreeMap::new();
            opts.insert("public_key".to_string(), peer.public_key.clone());
            if peer.has_preshared_key {
                opts.insert("preshared_key_ref".to_string(), "wg_psk".to_string());
                if let Some(ref psk) = peer.preshared_key_secret {
                    opts.insert("preshared_key".to_string(), psk.clone());
                }
            }
            if !peer.allowed_ips.is_empty() {
                opts.insert("allowed_ips".to_string(), peer.allowed_ips.join(","));
            }
            if let Some(ka) = peer.persistent_keepalive {
                opts.insert("persistent_keepalive".to_string(), ka.to_string());
            }
            if !self.interface.addresses.is_empty() {
                opts.insert("address".to_string(), self.interface.addresses.join(","));
            }
            if !self.interface.dns.is_empty() {
                opts.insert("dns".to_string(), self.interface.dns.join(","));
            }
            if let Some(mtu) = self.interface.mtu {
                opts.insert("mtu".to_string(), mtu.to_string());
            }
            self.interface.amnezia.write_into_transport_opts(&mut opts);
            opts.insert(
                "mount_role".to_string(),
                if peer.is_exit_peer {
                    "exit_outbound"
                } else {
                    "mesh_peer"
                }
                .to_string(),
            );
            let cred = self
                .interface
                .private_key_secret
                .clone()
                .or_else(|| Some(self.interface.private_key_ref.clone()));
            nodes.push(OutboundNode::new(
                format!("wg-peer-{}", idx + 1),
                OutboundProtocol::WireGuard,
                server,
                port,
                cred,
                opts,
            ));
        }
        nodes
    }
}

/// Detect whether raw text looks like a WireGuard / AmneziaWG `wg-quick .conf` file.
pub fn is_wg_quick_conf(raw: &str) -> bool {
    let mut has_interface = false;
    let mut has_peer = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.eq_ignore_ascii_case("[interface]") {
            has_interface = true;
        } else if t.eq_ignore_ascii_case("[peer]") {
            has_peer = true;
        }
    }
    has_interface && has_peer
}

/// Losslessly parse a WireGuard / AmneziaWG `wg-quick .conf` payload into `WgQuickConfig`.
pub fn parse_wg_quick_conf(raw: &str) -> Result<WgQuickConfig, ConfigError> {
    if raw.len() > MAX_IMPORT_PAYLOAD_BYTES {
        return Err(ConfigError::ParseError(
            "wg-quick config exceeds 1 MiB limit".to_string(),
        ));
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        Interface,
        Peer,
    }

    let mut section = Section::None;
    let mut iface = WgQuickInterface {
        private_key_ref: "wg_private_key".to_string(),
        ..Default::default()
    };
    let mut peers: Vec<WgQuickPeer> = Vec::new();
    let mut cur_peer: Option<WgQuickPeer> = None;

    for line in raw.lines() {
        let cleaned = strip_wg_comment(line).trim();
        if cleaned.is_empty() {
            continue;
        }
        if let Some(sec) = cleaned.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some(peer) = cur_peer.take() {
                validate_peer(&peer)?;
                peers.push(peer);
            }
            section = match sec.trim().to_ascii_lowercase().as_str() {
                "interface" => Section::Interface,
                "peer" => {
                    cur_peer = Some(WgQuickPeer {
                        public_key: String::new(),
                        has_preshared_key: false,
                        preshared_key_secret: None,
                        allowed_ips: Vec::new(),
                        endpoint_host: None,
                        endpoint_port: None,
                        persistent_keepalive: None,
                        is_exit_peer: false,
                    });
                    Section::Peer
                }
                _ => Section::None,
            };
            continue;
        }
        let Some((k_raw, v_raw)) = cleaned.split_once('=') else {
            continue;
        };
        let key = k_raw.trim().to_ascii_lowercase();
        let val = v_raw.trim();
        match section {
            Section::Interface => parse_interface_field(&mut iface, &key, val)?,
            Section::Peer => {
                if let Some(ref mut peer) = cur_peer {
                    parse_peer_field(peer, &key, val)?;
                }
            }
            Section::None => {}
        }
    }
    if let Some(peer) = cur_peer.take() {
        validate_peer(&peer)?;
        peers.push(peer);
    }
    if !iface.has_private_key {
        return Err(ConfigError::ParseError(
            "wg-quick [Interface] missing PrivateKey".to_string(),
        ));
    }
    if peers.is_empty() {
        return Err(ConfigError::ParseError(
            "wg-quick config missing at least one [Peer] section".to_string(),
        ));
    }
    Ok(WgQuickConfig {
        interface: iface,
        peers,
    })
}

fn parse_interface_field(
    iface: &mut WgQuickInterface,
    key: &str,
    val: &str,
) -> Result<(), ConfigError> {
    match key {
        "privatekey" if !val.is_empty() => {
            iface.has_private_key = true;
            iface.private_key_secret = Some(val.to_string());
        }
        "address" => iface.addresses.extend(split_csv(val)),
        "dns" => iface.dns.extend(split_csv(val)),
        "mtu" => {
            let mtu = val
                .parse::<u16>()
                .map_err(|_| ConfigError::ParseError(format!("invalid wg MTU: {val}")))?;
            if !(576..=9000).contains(&mtu) {
                return Err(ConfigError::ParseError(format!(
                    "wg MTU out of range: {mtu}"
                )));
            }
            iface.mtu = Some(mtu);
        }
        "listenport" => {
            iface.listen_port =
                Some(val.parse::<u16>().map_err(|_| {
                    ConfigError::ParseError(format!("invalid wg ListenPort: {val}"))
                })?);
        }
        other => {
            iface.amnezia.parse_field(other, val)?;
        }
    }
    Ok(())
}

fn parse_peer_field(peer: &mut WgQuickPeer, key: &str, val: &str) -> Result<(), ConfigError> {
    match key {
        "publickey" => peer.public_key = val.to_string(),
        "presharedkey" if !val.is_empty() => {
            peer.has_preshared_key = true;
            peer.preshared_key_secret = Some(val.to_string());
        }
        "allowedips" => {
            let cidrs = split_csv(val);
            if cidrs.iter().any(|c| c == "0.0.0.0/0" || c == "::/0") {
                peer.is_exit_peer = true;
            }
            peer.allowed_ips.extend(cidrs);
        }
        "endpoint" => {
            let (host, port) = split_host_port(val, 51820)?;
            peer.endpoint_host = Some(host);
            peer.endpoint_port = Some(port);
        }
        "persistentkeepalive" => {
            peer.persistent_keepalive = Some(val.parse::<u16>().map_err(|_| {
                ConfigError::ParseError(format!("invalid wg PersistentKeepalive: {val}"))
            })?);
        }
        _ => {}
    }
    Ok(())
}

/// Parse `wg-quick .conf` directly into a unified `ImportReport`.
pub fn parse_wg_quick_report(raw: &str) -> Result<ImportReport, ConfigError> {
    let cfg = parse_wg_quick_conf(raw)?;
    let nodes = cfg.to_outbound_nodes();
    Ok(ImportReport {
        format: "wg_quick_conf".to_string(),
        nodes,
        wg_quick: Some(cfg),
        ..Default::default()
    })
}

fn validate_peer(peer: &WgQuickPeer) -> Result<(), ConfigError> {
    if peer.public_key.trim().is_empty() {
        return Err(ConfigError::ParseError(
            "wg-quick [Peer] missing PublicKey".to_string(),
        ));
    }
    Ok(())
}

fn split_csv(val: &str) -> Vec<String> {
    val.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn strip_wg_comment(line: &str) -> &str {
    line.split(['#', ';']).next().unwrap_or(line)
}
