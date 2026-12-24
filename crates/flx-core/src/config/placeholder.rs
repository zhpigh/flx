//! Airport announcement / informational placeholder node detection & auto-demotion.
//!
//! Subscription feeds frequently include non-routable informational banners such as
//! `"Traffic Reset: 29 Days Left"`, `"Expire Date: 2027/01/13"`, `"26.59 GB | 200 GB"`,
//! or dummy records pointing at `127.0.0.53` / `127.0.0.1` / `0.0.0.0` / `198.18.x.x`.
//! Because loopback probes answer in 0~1 ms, these fake nodes must be flagged and skipped
//! or demoted in default-outbound selection, `auto:*` groups, latency recommendations, and `heal.run`.

use std::net::{IpAddr, Ipv4Addr};

use crate::config::{OutboundNode, OutboundProtocol, is_reserved_outbound_name};
use crate::outbound::DialerRegistry;

impl OutboundProtocol {
    /// Returns `true` when `flx` ships a real executable dialer for this protocol
    /// (built-in core dialers or `flx-proto` `default_dialer_registry`).
    /// Stage-2 descriptor-only / enterprise / mesh-overlay / legacy-warn protocols return `false`.
    pub const fn is_dialable(self) -> bool {
        matches!(
            self,
            Self::Direct
                | Self::Reject
                | Self::Socks5
                | Self::HttpConnect
                | Self::Vless
                | Self::Hysteria2
                | Self::Tuic
                | Self::Shadowsocks
                | Self::Shadowsocks2022
                | Self::Trojan
                | Self::WireGuard
                | Self::Vmess
                | Self::AnyTls
                | Self::Ssh
        )
    }
}

const PLACEHOLDER_NAME_KEYWORDS: &[&str] = &[
    "traffic reset",
    "expire date",
    "expiration",
    "remaining",
    "days left",
    "next reset",
    "reset date",
    "剩余流量",
    "流量剩余",
    "套餐到期",
    "到期时间",
    "过期时间",
    "距离下次重置",
    "下次重置",
    "官网",
    "重置",
    "永久域名",
    "最新地址",
    "公告",
    "续费",
    "有效期",
    "节点更新",
];

/// Returns `true` if `compact` (lowercased, whitespace-stripped) contains a real numeric
/// traffic-quota separator such as `26.59gb|200gb`, `26.59gb/200gb`, `1.5tb|2tb`, or `500mb|10gb`.
/// Requires an ASCII digit immediately preceding the unit so ISO country codes like `"GB | London 01"`
/// or `"UK-GB | 01"` are NEVER misclassified as placeholders.
fn has_numeric_quota_pattern(compact: &str) -> bool {
    let bytes = compact.as_bytes();
    for pat in ["gb|", "tb|", "mb|", "gb/", "tb/", "mb/"] {
        let mut start = 0;
        while let Some(rel) = compact[start..].find(pat) {
            let idx = start + rel;
            if idx > 0 && bytes[idx - 1].is_ascii_digit() {
                return true;
            }
            start = idx + pat.len();
        }
    }
    false
}

/// Returns `true` if the node name matches common airport informational banner patterns.
pub fn is_info_placeholder_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if PLACEHOLDER_NAME_KEYWORDS
        .iter()
        .any(|kw| lower.contains(kw))
    {
        return true;
    }
    // Catch compact quota forms like "26.59 GB | 200 GB", "26.59GB|200GB", or "26.59 GB / 200 GB"
    let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
    has_numeric_quota_pattern(&compact)
}

/// Returns `true` if `server` is a hard non-routable placeholder address (`empty`, `0.0.0.0/8`,
/// `::`, `198.18.0.0/15` Fake-IP, or `127.0.0.53` systemd-resolved stub).
pub fn is_hard_placeholder_server(server: &str) -> bool {
    let trimmed = server.trim();
    if trimmed.is_empty() {
        return true;
    }
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    let Ok(ip) = unbracketed.parse::<IpAddr>() else {
        return false;
    };
    let effective = match ip {
        IpAddr::V6(v6) => {
            if v6.is_unspecified() {
                return true;
            }
            match v6.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(v6),
            }
        }
        IpAddr::V4(v4) => IpAddr::V4(v4),
    };
    match effective {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            let is_this_net = oct[0] == 0;
            let is_fake_ip = oct[0] == 198 && (oct[1] == 18 || oct[1] == 19);
            let is_stub_loopback = v4 == Ipv4Addr::new(127, 0, 0, 53);
            is_this_net || is_fake_ip || is_stub_loopback
        }
        IpAddr::V6(v6) => v6.is_unspecified(),
    }
}

/// Returns `true` if `server` is empty, loopback (`127.0.0.0/8`, `::1`, `localhost`),
/// unspecified (`0.0.0.0/8`, `::`), or Fake-IP (`198.18.0.0/15`).
pub fn is_placeholder_server(server: &str) -> bool {
    let trimmed = server.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") {
        return true;
    }
    let unbracketed = lower
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&lower);
    let Ok(ip) = unbracketed.parse::<IpAddr>() else {
        return false;
    };
    let effective = match ip {
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() {
                return true;
            }
            match v6.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(v6),
            }
        }
        IpAddr::V4(v4) => IpAddr::V4(v4),
    };
    match effective {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            v4.is_loopback() || oct[0] == 0 || (oct[0] == 198 && (oct[1] == 18 || oct[1] == 19))
        }
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified(),
    }
}

/// Unified predicate identifying airport informational / non-routable placeholder nodes.
///
/// Built-in `direct` and `reject` outbounds are never classified as info placeholder nodes.
/// Any proxy node whose server is loopback/unspecified/Fake-IP (`127.0.0.0/8`, `::1`, `0.0.0.0`,
/// `198.18.0.0/15`), has `port == 0`, or whose name matches airport announcement keywords
/// returns `true`.
pub fn is_info_placeholder_node(node: &OutboundNode) -> bool {
    if matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    ) || is_reserved_outbound_name(&node.name)
    {
        return false;
    }
    node.port == 0 || is_placeholder_server(&node.server) || is_info_placeholder_name(&node.name)
}

/// Returns `true` if the node is strictly non-routable even when no public nodes exist
/// (e.g. name-matched announcement banner, `127.0.0.53`, `0.0.0.0`, `198.18.0.0/15`, or `port == 0`).
pub fn is_hard_info_placeholder_node(node: &OutboundNode) -> bool {
    if matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    ) || is_reserved_outbound_name(&node.name)
    {
        return false;
    }
    node.port == 0
        || is_hard_placeholder_server(&node.server)
        || is_info_placeholder_name(&node.name)
}

/// Filter proxy nodes for automatic routing pools (`auto:fastest`, `auto:<REGION>`):
/// - Always excludes built-ins (`direct`/`reject`), non-dialable Stage-2 descriptor protocols,
///   and hard info placeholders (banners, `127.0.0.53`, `0.0.0.0`, `198.18.0.0/15`, `port == 0`).
/// - Whenever at least one real non-placeholder dialable node exists in `nodes`, excludes all
///   `is_info_placeholder_node` entries (including `127.0.0.1` / `::1`) so 0~1 ms loopback
///   placeholders can never hijack routing or speed-first pools.
pub fn filter_routable_proxy_nodes(nodes: &[OutboundNode]) -> Vec<&OutboundNode> {
    filter_routable_proxy_nodes_by(nodes, |n| n.protocol.is_dialable())
}

/// Filter routable proxy nodes against a live `DialerRegistry` (never counts or selects
/// protocols lacking a registered dialer in `registry`).
pub fn filter_routable_proxy_nodes_with_registry<'a>(
    nodes: &'a [OutboundNode],
    registry: &DialerRegistry,
) -> Vec<&'a OutboundNode> {
    filter_routable_proxy_nodes_by(nodes, |n| {
        n.protocol.is_dialable() && registry.resolve_for_node(n).is_some()
    })
}

fn filter_routable_proxy_nodes_by<F>(nodes: &[OutboundNode], is_dialable: F) -> Vec<&OutboundNode>
where
    F: Fn(&OutboundNode) -> bool,
{
    let is_proxy_dialable = |n: &OutboundNode| {
        !matches!(
            n.protocol,
            OutboundProtocol::Direct | OutboundProtocol::Reject
        ) && !is_reserved_outbound_name(&n.name)
            && is_dialable(n)
    };
    let real: Vec<&OutboundNode> = nodes
        .iter()
        .filter(|n| is_proxy_dialable(n) && !is_info_placeholder_node(n))
        .collect();
    if !real.is_empty() {
        return real;
    }
    nodes
        .iter()
        .filter(|n| is_proxy_dialable(n) && !is_hard_info_placeholder_node(n))
        .collect()
}

/// Choose a safe default outbound from `nodes`:
/// returns the first real (non-builtin, dialable, non-placeholder) proxy node, or `"direct"`.
/// Never selects a non-dialable descriptor-only protocol node.
pub fn select_default_outbound(nodes: &[OutboundNode]) -> String {
    nodes
        .iter()
        .find(|n| {
            !matches!(
                n.protocol,
                OutboundProtocol::Direct | OutboundProtocol::Reject
            ) && n.protocol.is_dialable()
                && !is_reserved_outbound_name(&n.name)
                && !is_info_placeholder_node(n)
        })
        .map(|n| n.name.clone())
        .unwrap_or_else(|| "direct".to_string())
}

/// Choose a safe default outbound validated against a live `DialerRegistry`
/// (strictly skips any node whose protocol is not registered in `registry`).
pub fn select_default_outbound_with_registry(
    nodes: &[OutboundNode],
    registry: &DialerRegistry,
) -> String {
    nodes
        .iter()
        .find(|n| {
            !matches!(
                n.protocol,
                OutboundProtocol::Direct | OutboundProtocol::Reject
            ) && registry.resolve_for_node(n).is_some()
                && !is_reserved_outbound_name(&n.name)
                && !is_info_placeholder_node(n)
        })
        .map(|n| n.name.clone())
        .unwrap_or_else(|| "direct".to_string())
}

/// Choose a safe default fallback outbound after removing the active outbound:
/// returns the first remaining real (non-builtin, dialable, non-placeholder) proxy node, or `"direct"`.
pub fn select_safe_fallback_outbound(nodes: &[OutboundNode]) -> String {
    select_default_outbound(nodes)
}
