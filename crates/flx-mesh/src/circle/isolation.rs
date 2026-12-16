//! Cross-circle packet, MagicDNS, and VPN Share fail-closed evaluation engine.

use std::net::Ipv4Addr;

use crate::circle::manager::CircleManager;
use crate::circle::{CrossCircleDenyReason, CrossCircleVerdict, VpnSharePolicy, VpnShareVerdict};
use crate::magic_dns::MAGIC_DNS_TLD;

impl CircleManager {
    /// Evaluate packet forwarding from `(src_circle, src_peer)` to `(dst_ip, dst_port)`.
    pub fn evaluate_packet(
        &self,
        src_circle: &str,
        src_peer: &str,
        dst_ip: Ipv4Addr,
        dst_port: u16,
    ) -> CrossCircleVerdict {
        let Some(src) = self.circles.get(src_circle) else {
            return deny_verdict(CrossCircleDenyReason::UnknownCircle, src_circle, None);
        };
        if !src.enabled {
            return deny_verdict(CrossCircleDenyReason::CircleDisabled, src_circle, None);
        }
        if !src.peers.get(src_peer).is_some_and(|p| p.online) {
            return deny_verdict(CrossCircleDenyReason::UnknownPeer, src_circle, None);
        }
        let octets = dst_ip.octets();
        let is_cgnat = octets[0] == 100 && (octets[1] & 0xC0) == 64;
        if !is_cgnat {
            return CrossCircleVerdict::AllowExternalEgress {
                circle_id: src_circle.to_string(),
            };
        }
        if octets[1] == 64 && octets[2] == src.subnet_slot {
            return CrossCircleVerdict::AllowSameCircle {
                circle_id: src_circle.to_string(),
                resolved_ip: Some(dst_ip),
            };
        }
        let Some(dst_circle_id) = (octets[1] == 64)
            .then(|| self.slot_to_circle.get(&octets[2]))
            .flatten()
        else {
            return deny_verdict(
                CrossCircleDenyReason::UnallocatedCgnatTarget,
                src_circle,
                None,
            );
        };
        let Some(dst) = self.circles.get(dst_circle_id) else {
            return deny_verdict(
                CrossCircleDenyReason::HardIsolated,
                src_circle,
                Some(dst_circle_id.clone()),
            );
        };
        if !dst.enabled {
            return deny_verdict(
                CrossCircleDenyReason::TargetCircleDisabled,
                src_circle,
                Some(dst_circle_id.clone()),
            );
        }
        let Some(dst_peer) = dst.peers.values().find(|p| p.virtual_ip == dst_ip) else {
            return deny_verdict(
                CrossCircleDenyReason::HardIsolated,
                src_circle,
                Some(dst_circle_id.clone()),
            );
        };
        let matched = self.bridges.iter().any(|b| {
            b.src_circle == src_circle
                && b.src_peer == src_peer
                && b.dst_circle == *dst_circle_id
                && b.dst_peer == dst_peer.peer_id
                && b.dst_port == dst_port
        });
        if matched {
            CrossCircleVerdict::AllowByBridge {
                src_circle: src_circle.to_string(),
                dst_circle: dst_circle_id.clone(),
                dst_peer: dst_peer.peer_id.clone(),
                dst_port: Some(dst_port),
                resolved_ip: Some(dst_ip),
            }
        } else {
            deny_verdict(
                CrossCircleDenyReason::HardIsolated,
                src_circle,
                Some(dst_circle_id.clone()),
            )
        }
    }

    /// Evaluate a MagicDNS query (`<device>.<circle>.flx`) from `(src_circle, src_peer)`.
    pub fn evaluate_dns_query(
        &self,
        src_circle: &str,
        src_peer: &str,
        fqdn: &str,
    ) -> CrossCircleVerdict {
        let Some(src) = self.circles.get(src_circle) else {
            return deny_verdict(CrossCircleDenyReason::UnknownCircle, src_circle, None);
        };
        if !src.enabled {
            return deny_verdict(CrossCircleDenyReason::CircleDisabled, src_circle, None);
        }
        if !src.peers.get(src_peer).is_some_and(|p| p.online) {
            return deny_verdict(CrossCircleDenyReason::UnknownPeer, src_circle, None);
        }
        let trimmed = fqdn.trim().trim_end_matches('.').to_ascii_lowercase();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return deny_verdict(CrossCircleDenyReason::InvalidDnsName, src_circle, None);
        }
        let Some(without_tld) = trimmed.strip_suffix(&format!(".{MAGIC_DNS_TLD}")) else {
            return CrossCircleVerdict::AllowExternalEgress {
                circle_id: src_circle.to_string(),
            };
        };
        let parts: Vec<&str> = without_tld.split('.').collect();
        if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
            return deny_verdict(CrossCircleDenyReason::InvalidDnsName, src_circle, None);
        }
        let (device_slug, target_circle_id) = (parts[0], parts[1]);
        if target_circle_id == src_circle {
            return match src.peers.values().find(|p| p.device_slug == device_slug) {
                Some(peer) => CrossCircleVerdict::AllowSameCircle {
                    circle_id: src_circle.to_string(),
                    resolved_ip: Some(peer.virtual_ip),
                },
                None => deny_verdict(
                    CrossCircleDenyReason::UnknownPeer,
                    src_circle,
                    Some(src_circle.to_string()),
                ),
            };
        }
        let Some(dst) = self.circles.get(target_circle_id) else {
            return deny_verdict(
                CrossCircleDenyReason::CrossCircleDnsDenied,
                src_circle,
                Some(target_circle_id.to_string()),
            );
        };
        if !dst.enabled {
            return deny_verdict(
                CrossCircleDenyReason::TargetCircleDisabled,
                src_circle,
                Some(target_circle_id.to_string()),
            );
        }
        let bridged_peer = dst.peers.values().find(|peer| {
            peer.device_slug == device_slug
                && self.bridges.iter().any(|b| {
                    b.src_circle == src_circle
                        && b.src_peer == src_peer
                        && b.dst_circle == target_circle_id
                        && b.dst_peer == peer.peer_id
                })
        });
        match bridged_peer {
            Some(peer) => CrossCircleVerdict::AllowByBridge {
                src_circle: src_circle.to_string(),
                dst_circle: target_circle_id.to_string(),
                dst_peer: peer.peer_id.clone(),
                dst_port: None,
                resolved_ip: Some(peer.virtual_ip),
            },
            None => deny_verdict(
                CrossCircleDenyReason::CrossCircleDnsDenied,
                src_circle,
                Some(target_circle_id.to_string()),
            ),
        }
    }

    /// Evaluate whether `(src_circle, src_peer)` is allowed to borrow VPN egress.
    pub fn evaluate_vpn_share_egress(&self, src_circle: &str, src_peer: &str) -> VpnShareVerdict {
        let Some(circle) = self.circles.get(src_circle) else {
            return VpnShareVerdict::Denied {
                circle_id: src_circle.to_string(),
                reason: "unknown_circle",
                exposes_subscription_secrets: false,
            };
        };
        if !circle.enabled {
            return VpnShareVerdict::Denied {
                circle_id: src_circle.to_string(),
                reason: "circle_disabled",
                exposes_subscription_secrets: false,
            };
        }
        if !circle.peers.get(src_peer).is_some_and(|p| p.online) {
            return VpnShareVerdict::Denied {
                circle_id: src_circle.to_string(),
                reason: "unknown_peer",
                exposes_subscription_secrets: false,
            };
        }
        match &circle.vpn_share_policy {
            VpnSharePolicy::Disabled => VpnShareVerdict::Denied {
                circle_id: src_circle.to_string(),
                reason: "vpn_share_disabled",
                exposes_subscription_secrets: false,
            },
            VpnSharePolicy::ExitOnly { target_group_id } => VpnShareVerdict::Allowed {
                circle_id: src_circle.to_string(),
                target_group_id: target_group_id.clone(),
                mode: "exit_only",
                exposes_subscription_secrets: false,
            },
            VpnSharePolicy::FullSubSync { target_group_id } => VpnShareVerdict::Allowed {
                circle_id: src_circle.to_string(),
                target_group_id: target_group_id.clone(),
                mode: "full_sub_sync",
                exposes_subscription_secrets: true,
            },
        }
    }
}

fn deny_verdict(
    reason: CrossCircleDenyReason,
    src_circle: &str,
    dst_circle: Option<String>,
) -> CrossCircleVerdict {
    CrossCircleVerdict::Deny {
        reason,
        src_circle: src_circle.to_string(),
        dst_circle,
    }
}
