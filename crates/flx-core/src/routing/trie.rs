use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Reverse-label trie for fast O(labels) domain suffix matching.
#[derive(Debug, Default, Clone)]
pub struct DomainSuffixTrie {
    root: TrieNode,
}

#[derive(Debug, Default, Clone)]
struct TrieNode {
    children: BTreeMap<String, TrieNode>,
    terminal: bool,
}

impl DomainSuffixTrie {
    pub fn insert(&mut self, suffix: &str) {
        let normalized = suffix.trim().trim_matches('.').to_ascii_lowercase();
        if normalized.is_empty() {
            return;
        }
        let mut node = &mut self.root;
        for label in normalized.rsplit('.') {
            node = node.children.entry(label.to_string()).or_default();
        }
        node.terminal = true;
    }

    pub fn matches(&self, domain: &str) -> bool {
        let normalized = domain.trim().trim_matches('.').to_ascii_lowercase();
        if normalized.is_empty() {
            return false;
        }
        let mut node = &self.root;
        for label in normalized.rsplit('.') {
            if node.terminal {
                return true;
            }
            let Some(next) = node.children.get(label) else {
                return false;
            };
            node = next;
        }
        node.terminal
    }
}

/// Parsed IPv4 or IPv6 CIDR prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IpCidr {
    V4 {
        network: u32,
        mask: u32,
        prefix: u8,
    },
    V6 {
        network: u128,
        mask: u128,
        prefix: u8,
    },
}

impl IpCidr {
    pub fn parse(input: &str) -> Option<Self> {
        let (addr_str, prefix_str) = input.trim().split_once('/')?;
        let prefix: u8 = prefix_str.parse().ok()?;
        match addr_str.parse::<IpAddr>().ok()? {
            IpAddr::V4(v4) => {
                if prefix > 32 {
                    return None;
                }
                let mask = if prefix == 0 {
                    0
                } else {
                    !0u32 << (32 - prefix)
                };
                let network = u32::from(v4) & mask;
                Some(Self::V4 {
                    network,
                    mask,
                    prefix,
                })
            }
            IpAddr::V6(v6) => {
                if prefix > 128 {
                    return None;
                }
                let mask = if prefix == 0 {
                    0
                } else {
                    !0u128 << (128 - prefix)
                };
                let network = u128::from(v6) & mask;
                Some(Self::V6 {
                    network,
                    mask,
                    prefix,
                })
            }
        }
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        match (*self, ip) {
            (Self::V4 { network, mask, .. }, IpAddr::V4(v4)) => (u32::from(v4) & mask) == network,
            (Self::V6 { network, mask, .. }, IpAddr::V6(v6)) => (u128::from(v6) & mask) == network,
            _ => false,
        }
    }

    pub fn subsumes(&self, other: &Self) -> bool {
        match (*self, *other) {
            (
                Self::V4 {
                    network: n1,
                    mask: m1,
                    prefix: p1,
                },
                Self::V4 {
                    network: n2,
                    prefix: p2,
                    ..
                },
            ) => p1 <= p2 && (n2 & m1) == n1,
            (
                Self::V6 {
                    network: n1,
                    mask: m1,
                    prefix: p1,
                },
                Self::V6 {
                    network: n2,
                    prefix: p2,
                    ..
                },
            ) => p1 <= p2 && (n2 & m1) == n1,
            _ => false,
        }
    }

    pub fn network_v4(&self) -> Option<Ipv4Addr> {
        match *self {
            Self::V4 { network, .. } => Some(Ipv4Addr::from(network)),
            Self::V6 { .. } => None,
        }
    }

    pub fn network_v6(&self) -> Option<Ipv6Addr> {
        match *self {
            Self::V6 { network, .. } => Some(Ipv6Addr::from(network)),
            Self::V4 { .. } => None,
        }
    }
}
