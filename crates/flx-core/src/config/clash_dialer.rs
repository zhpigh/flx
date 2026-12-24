//! Clash/Mihomo `dialer-proxy` acyclic multi-hop chain validator & endpoint resolver (`MAX_HOPS=4`).

use serde::{Deserialize, Serialize};

use crate::config::surge::SurgeProxyGroup;
use crate::config::{ConfigError, OutboundNode, OutboundProtocol};
use crate::vec_map::VecMap;

/// Maximum permitted hops in a `dialer-proxy` proxy chain before rejecting as excessive.
pub const MAX_DIALER_CHAIN_HOPS: usize = 4;

/// Validated `dialer-proxy` hop chain resolved from Clash `proxies:` entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialerProxyChain {
    pub node_name: String,
    pub hops: Vec<String>,
}

impl DialerProxyChain {
    /// Upstream hop names in outermost-first execution dial order.
    pub fn dial_order_hops(&self) -> Vec<&str> {
        self.hops.iter().rev().map(String::as_str).collect()
    }
}

/// Validate `dialer-proxy` links across all parsed nodes (rejecting cycles, duplicates, >4 hops).
pub fn validate_dialer_proxy_chains(
    nodes: &[OutboundNode],
) -> Result<Vec<DialerProxyChain>, ConfigError> {
    validate_dialer_proxy_chains_with_groups(nodes, &[])
}

/// Strictly validate `dialer-proxy` & `proxy-groups` chains, also failing closed on missing upstreams.
pub fn validate_dialer_proxy_chains_strict(
    nodes: &[OutboundNode],
    groups: &[SurgeProxyGroup],
) -> Result<Vec<DialerProxyChain>, ConfigError> {
    validate_dialer_proxy_chains_checked(nodes, groups, true).map(|(c, _)| c)
}

/// Validate `dialer-proxy` and `proxy-groups` dependency graph for direct/indirect cycles,
/// duplicate proxy/group names, and chains deeper than `MAX_DIALER_CHAIN_HOPS`.
pub fn validate_dialer_proxy_chains_with_groups(
    nodes: &[OutboundNode],
    groups: &[SurgeProxyGroup],
) -> Result<Vec<DialerProxyChain>, ConfigError> {
    validate_dialer_proxy_chains_checked(nodes, groups, false).map(|(c, _)| c)
}

/// Core validator returning `(chains, unresolved_upstream_node_names)` and optionally failing closed
/// when `require_known_upstream` is `true`.
pub fn validate_dialer_proxy_chains_checked(
    nodes: &[OutboundNode],
    groups: &[SurgeProxyGroup],
    require_known_upstream: bool,
) -> Result<(Vec<DialerProxyChain>, Vec<String>), ConfigError> {
    let mut seen_names: Vec<&str> = Vec::new();
    let mut next_hop: VecMap<&str, &str> = VecMap::new();
    let mut edges: VecMap<&str, Vec<&str>> = VecMap::new();

    for node in nodes {
        let name = node.name.trim();
        if seen_names.contains(&name) {
            return Err(ConfigError::ParseError(format!(
                "duplicate proxy or group name detected: '{name}'"
            )));
        }
        seen_names.push(name);
        if let Some(dp) = node
            .transport_options
            .get("dialer_proxy")
            .or_else(|| node.transport_options.get("dialer-proxy"))
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if dp.chars().any(char::is_control) {
                return Err(ConfigError::ParseError(
                    "dialer-proxy contains forbidden control characters".to_string(),
                ));
            }
            next_hop.insert(name, dp);
            edges.entry(name).or_default().push(dp);
        }
    }
    for group in groups {
        let gname = group.name.trim();
        if seen_names.contains(&gname) {
            return Err(ConfigError::ParseError(format!(
                "duplicate proxy or group name detected: '{gname}'"
            )));
        }
        seen_names.push(gname);
        let members: Vec<&str> = group
            .members
            .iter()
            .map(|m| m.trim())
            .filter(|m| !m.is_empty())
            .collect();
        edges.entry(gname).or_default().extend(members);
    }

    let mut missing_nodes = Vec::new();
    for (&node_name, &dp) in &next_hop {
        if !dp.eq_ignore_ascii_case("DIRECT") && !seen_names.contains(&dp) {
            if require_known_upstream {
                return Err(ConfigError::ParseError(format!(
                    "dialer-proxy upstream not found for node '{node_name}'"
                )));
            }
            missing_nodes.push(node_name.to_string());
        }
    }

    let mut stack: Vec<&str> = Vec::new();
    for &start in edges.keys() {
        stack.clear();
        stack.push(start);
        dfs_check_cycle_and_depth(start, &edges, &mut stack)?;
    }

    let mut chains = Vec::new();
    for node in nodes {
        let name = node.name.trim();
        let Some(&first_hop) = next_hop.get(name) else {
            continue;
        };
        let mut hops = Vec::new();
        let mut cur = first_hop;
        loop {
            hops.push(cur.to_string());
            match next_hop.get(cur) {
                Some(&nxt) => cur = nxt,
                None => break,
            }
        }
        chains.push(DialerProxyChain {
            node_name: name.to_string(),
            hops,
        });
    }
    Ok((chains, missing_nodes))
}

fn dfs_check_cycle_and_depth<'a>(
    cur: &'a str,
    edges: &VecMap<&'a str, Vec<&'a str>>,
    stack: &mut Vec<&'a str>,
) -> Result<(), ConfigError> {
    let Some(neighbors) = edges.get(cur) else {
        return Ok(());
    };
    for &nxt in neighbors {
        if stack.contains(&nxt) {
            stack.push(nxt);
            return Err(ConfigError::ParseError(format!(
                "dialer-proxy cycle detected: {}",
                stack.join(" -> ")
            )));
        }
        if stack.len() > MAX_DIALER_CHAIN_HOPS {
            return Err(ConfigError::ParseError(format!(
                "dialer-proxy chain for '{}' exceeds max hops ({MAX_DIALER_CHAIN_HOPS})",
                stack[0]
            )));
        }
        stack.push(nxt);
        dfs_check_cycle_and_depth(nxt, edges, stack)?;
        stack.pop();
    }
    Ok(())
}

/// Strictly resolve a node's `dialer-proxy` chain into outermost-first `host:port` endpoints
/// ready for multi-hop tunneling (`<= MAX_DIALER_CHAIN_HOPS`, acyclic, all hops present).
pub fn resolve_dialer_via_hops(
    node_name: &str,
    nodes: &[OutboundNode],
) -> Result<Vec<String>, ConfigError> {
    let chains = validate_dialer_proxy_chains_strict(nodes, &[])?;
    let target = node_name.trim();
    if !nodes.iter().any(|n| n.name.trim() == target) {
        return Err(ConfigError::ParseError(format!(
            "dialer-proxy target node not found: '{target}'"
        )));
    }
    let Some(chain) = chains.iter().find(|c| c.node_name == target) else {
        return Ok(Vec::new());
    };
    let mut via_hops = Vec::with_capacity(chain.hops.len());
    for hop_name in chain.dial_order_hops() {
        if hop_name.eq_ignore_ascii_case("DIRECT") {
            continue;
        }
        let hop_node = nodes
            .iter()
            .find(|n| n.name.trim() == hop_name)
            .ok_or_else(|| {
                ConfigError::ParseError(format!("dialer-proxy upstream not found: '{hop_name}'"))
            })?;
        if hop_node.server.trim().is_empty() || hop_node.port == 0 {
            return Err(ConfigError::ParseError(format!(
                "dialer-proxy upstream '{hop_name}' has invalid endpoint"
            )));
        }
        let host = hop_node.server.trim();
        let addr = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]:{}", hop_node.port)
        } else {
            format!("{host}:{}", hop_node.port)
        };
        let spec = match hop_node.protocol {
            OutboundProtocol::Socks5 => format!("socks5://{addr}"),
            OutboundProtocol::HttpConnect => format!("http://{addr}"),
            _ => addr,
        };
        via_hops.push(spec);
    }
    Ok(via_hops)
}
