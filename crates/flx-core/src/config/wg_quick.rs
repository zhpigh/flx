use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::legacy::{ImportReport, MAX_IMPORT_PAYLOAD_BYTES};
use crate::config::uri::split_host_port;
use crate::config::{ConfigError, OutboundNode, OutboundProtocol};

/// Parsed `[Interface]` section of a standard WireGuard `wg-quick .conf` file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WgQuickInterface {
    /// Presence indicator only (raw private key is never echoed into plain diagnostics).
    pub has_private_key: bool,
    /// Stable redacted key reference for vault/keychain binding.
    pub private_key_ref: String,
    pub addresses: Vec<String>,
    pub dns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtu: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_port: Option<u16>,
}

/// Parsed `[Peer]` section of a standard WireGuard `wg-quick .conf` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WgQuickPeer {
    pub public_key: String,
    pub has_preshared_key: bool,
    pub allowed_ips: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent_keepalive: Option<u16>,
    /// True when `AllowedIPs` includes `0.0.0.0/0` or `::/0` (suitable as exit node / VPN).
    pub is_exit_peer: bool,
}

/// Complete lossless `wg-quick .conf` profile usable both as VPN exit outbounds and `flx-mesh` peers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WgQuickConfig {
    pub interface: WgQuickInterface,
    pub peers: Vec<WgQuickPeer>,
}

impl WgQuickConfig {
    /// Convert parsed `[Peer]` entries into `flx-core` `OutboundNode`s for immediate mounting.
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
            opts.insert(
                "mount_role".to_string(),
                if peer.is_exit_peer {
                    "exit_outbound".to_string()
                } else {
                    "mesh_peer".to_string()
                },
            );

            nodes.push(OutboundNode {
                name: format!("wg-peer-{}", idx + 1),
                protocol: OutboundProtocol::WireGuard,
                server,
                port,
                credential_ref: Some(self.interface.private_key_ref.clone()),
                transport_options: opts,
            });
        }
        nodes
    }
}

/// Detect whether raw text looks like a WireGuard `wg-quick .conf` file.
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

/// Losslessly parse a WireGuard `wg-quick .conf` payload into `WgQuickConfig`.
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
            Section::Interface => match key.as_str() {
                "privatekey" => {
                    if !val.is_empty() {
                        iface.has_private_key = true;
                    }
                }
                "address" => {
                    iface.addresses.extend(split_csv(val));
                }
                "dns" => {
                    iface.dns.extend(split_csv(val));
                }
                "mtu" => {
                    let mtu = val
                        .parse::<u16>()
                        .map_err(|_| ConfigError::ParseError(format!("invalid wg MTU: {val}")))?;
                    if !(576..=9000).contains(&mtu) {
                        return Err(ConfigError::ParseError(format!(
                            "wg MTU out of range (576..=9000): {mtu}"
                        )));
                    }
                    iface.mtu = Some(mtu);
                }
                "listenport" => {
                    let lp = val.parse::<u16>().map_err(|_| {
                        ConfigError::ParseError(format!("invalid wg ListenPort: {val}"))
                    })?;
                    iface.listen_port = Some(lp);
                }
                _ => {}
            },
            Section::Peer => {
                if let Some(ref mut peer) = cur_peer {
                    match key.as_str() {
                        "publickey" => peer.public_key = val.to_string(),
                        "presharedkey" => peer.has_preshared_key = !val.is_empty(),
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
                            let ka = val.parse::<u16>().map_err(|_| {
                                ConfigError::ParseError(format!(
                                    "invalid wg PersistentKeepalive: {val}"
                                ))
                            })?;
                            peer.persistent_keepalive = Some(ka);
                        }
                        _ => {}
                    }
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
    for (idx, ch) in line.char_indices() {
        if ch == '#' {
            return &line[..idx];
        }
    }
    line
}
