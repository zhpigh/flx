//! Source-IP & Virtual-LAN Circle CIDR access control for the HTTP MCP server.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use serde_json::Value;

/// IPv4 or IPv6 CIDR block for virtual LAN circle source-IP whitelisting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpCidr {
    V4 { network: u32, prefix: u8 },
    V6 { network: u128, prefix: u8 },
}

impl IpCidr {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let (ip_part, prefix_opt) = match trimmed.split_once('/') {
            Some((ip, p)) => (ip, Some(p)),
            None => (trimmed, None),
        };
        let ip: IpAddr = ip_part
            .parse()
            .map_err(|_| format!("invalid CIDR IP '{trimmed}'"))?;
        match ip {
            IpAddr::V4(v4) => {
                let prefix = match prefix_opt {
                    Some(p) => p
                        .parse::<u8>()
                        .map_err(|_| format!("invalid IPv4 prefix '{p}'"))?,
                    None => 32,
                };
                if prefix > 32 {
                    return Err(format!("IPv4 prefix > 32 in '{trimmed}'"));
                }
                let mask = if prefix == 0 {
                    0
                } else {
                    !0u32 << (32 - prefix)
                };
                Ok(Self::V4 {
                    network: u32::from(v4) & mask,
                    prefix,
                })
            }
            IpAddr::V6(v6) => {
                let prefix = match prefix_opt {
                    Some(p) => p
                        .parse::<u8>()
                        .map_err(|_| format!("invalid IPv6 prefix '{p}'"))?,
                    None => 128,
                };
                if prefix > 128 {
                    return Err(format!("IPv6 prefix > 128 in '{trimmed}'"));
                }
                let mask = if prefix == 0 {
                    0
                } else {
                    !0u128 << (128 - prefix)
                };
                Ok(Self::V6 {
                    network: u128::from(v6) & mask,
                    prefix,
                })
            }
        }
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let normalized = normalize_ip(ip);
        match (*self, normalized) {
            (Self::V4 { network, prefix }, IpAddr::V4(v4)) => {
                let mask = if prefix == 0 {
                    0
                } else {
                    !0u32 << (32 - prefix)
                };
                (u32::from(v4) & mask) == network
            }
            (Self::V6 { network, prefix }, IpAddr::V6(v6)) => {
                let mask = if prefix == 0 {
                    0
                } else {
                    !0u128 << (128 - prefix)
                };
                (u128::from(v6) & mask) == network
            }
            _ => false,
        }
    }
}

/// Normalize IPv4-mapped IPv6 (`::ffff:a.b.c.d`) to `IpAddr::V4` so dual-stack sockets cannot bypass ACL.
pub fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

/// Whitelisted Virtual LAN circle entry (`http_lan_circles`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanCircleWhitelist {
    pub circle_id: String,
    pub cidr: IpCidr,
}

/// Configuration for the HTTP MCP server.
#[derive(Debug, Clone)]
pub struct HttpMcpConfig {
    pub bind_addr: SocketAddr,
    pub allow_loopback: bool,
    pub lan_circles: Vec<LanCircleWhitelist>,
    pub extra_cidrs: Vec<IpCidr>,
}

impl Default for HttpMcpConfig {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 7891),
            allow_loopback: true,
            lan_circles: Vec::new(),
            extra_cidrs: Vec::new(),
        }
    }
}

impl HttpMcpConfig {
    /// Strict source-IP whitelist check on the verified TCP peer IP.
    pub fn is_peer_allowed(&self, peer_ip: IpAddr) -> bool {
        let norm = normalize_ip(peer_ip);
        if self.allow_loopback && is_loopback(norm) {
            return true;
        }
        if self.lan_circles.iter().any(|c| c.cidr.contains(norm)) {
            return true;
        }
        self.extra_cidrs.iter().any(|c| c.contains(norm))
    }

    pub fn circle_ids(&self) -> Vec<&str> {
        self.lan_circles
            .iter()
            .map(|c| c.circle_id.as_str())
            .collect()
    }
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6 == Ipv6Addr::LOCALHOST,
    }
}

/// Parse `--allow-lan-circle` specs (`<circle_id>=<cidr>` or `<circle_id>` with daemon CIDR lookup).
pub fn parse_lan_circle_whitelist(
    specs: &[String],
    extra_cidrs: &[String],
    daemon_circles: Option<&Value>,
) -> Result<(Vec<LanCircleWhitelist>, Vec<IpCidr>), String> {
    let mut circles = Vec::new();
    for spec in specs {
        if let Some((cid, cidr_str)) = spec.split_once('=') {
            circles.push(LanCircleWhitelist {
                circle_id: cid.trim().to_string(),
                cidr: IpCidr::parse(cidr_str)?,
            });
        } else {
            let cid = spec.trim();
            let resolved_cidr = daemon_circles
                .and_then(|v| find_circle_cidr_in_facts(v, cid))
                .unwrap_or_else(|| "100.64.0.0/10".to_string());
            circles.push(LanCircleWhitelist {
                circle_id: cid.to_string(),
                cidr: IpCidr::parse(&resolved_cidr)?,
            });
        }
    }
    let mut parsed_extra = Vec::new();
    for raw in extra_cidrs {
        parsed_extra.push(IpCidr::parse(raw)?);
    }
    Ok((circles, parsed_extra))
}

fn find_circle_cidr_in_facts(val: &Value, circle_id: &str) -> Option<String> {
    let arr = val.get("circles").and_then(Value::as_array)?;
    for item in arr {
        let id = item
            .get("id")
            .or_else(|| item.get("circle_id"))
            .and_then(Value::as_str);
        if id == Some(circle_id)
            && let Some(cidr) = item
                .get("cidr")
                .or_else(|| item.get("subnet"))
                .and_then(Value::as_str)
        {
            return Some(cidr.to_string());
        }
    }
    None
}
