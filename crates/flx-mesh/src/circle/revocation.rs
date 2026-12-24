//! Circle/peer/bridge revocation, VPN-share dangling reference cleanup,
//! and authoritative `CircleIsolationContext` builder for `MultiExitPlanner`.

use flx_core::{Actor, CircleIsolationContext, is_valid_peer_id};

use crate::circle::manager::{CircleManager, parse_circle_id, require_human, sanitize_err_snippet};
use crate::circle::{
    BridgeRule, CircleError, CirclePeer, CircleView, PERSONAL_CIRCLE_ID, VpnSharePolicy,
    VpnShareVerdict,
};

impl CircleManager {
    /// Permanently delete a non-personal circle, purging its subnet slot, root key, and bridges.
    pub fn delete_circle(
        &mut self,
        circle_id: &str,
        actor: &Actor,
    ) -> Result<CircleView, CircleError> {
        require_human(actor, "delete_circle")?;
        let slug = parse_circle_id(circle_id)?;
        if slug == PERSONAL_CIRCLE_ID {
            return Err(CircleError::InvalidCircleId(
                slug,
                "cannot delete built-in personal circle".to_string(),
            ));
        }
        let state = self
            .circles
            .remove(&slug)
            .ok_or_else(|| CircleError::CircleNotFound(slug.clone()))?;
        self.slot_to_circle.remove(&state.subnet_slot);
        self.bridges
            .retain(|b| b.src_circle != slug && b.dst_circle != slug);
        Ok(state.to_view())
    }

    /// Mark a peer offline inside `circle_id` without deleting its identity record.
    pub fn disconnect_peer(
        &mut self,
        circle_id: &str,
        peer_id: &str,
        actor: &Actor,
    ) -> Result<CirclePeer, CircleError> {
        require_human(actor, "disconnect_peer")?;
        let slug = parse_circle_id(circle_id)?;
        if !is_valid_peer_id(peer_id) {
            return Err(CircleError::InvalidPeerId(sanitize_err_snippet(peer_id)));
        }
        let circle = self
            .circles
            .get_mut(&slug)
            .ok_or_else(|| CircleError::CircleNotFound(slug.clone()))?;
        let peer = circle
            .peers
            .get_mut(peer_id)
            .ok_or_else(|| CircleError::PeerNotFound {
                circle_id: slug,
                peer_id: peer_id.to_string(),
            })?;
        peer.online = false;
        Ok(peer.clone())
    }

    /// Permanently remove a peer from `circle_id` and purge any bridges referencing `(circle_id, peer_id)`.
    pub fn remove_peer(
        &mut self,
        circle_id: &str,
        peer_id: &str,
        actor: &Actor,
    ) -> Result<CirclePeer, CircleError> {
        require_human(actor, "remove_peer")?;
        let slug = parse_circle_id(circle_id)?;
        if !is_valid_peer_id(peer_id) {
            return Err(CircleError::InvalidPeerId(sanitize_err_snippet(peer_id)));
        }
        let circle = self
            .circles
            .get_mut(&slug)
            .ok_or_else(|| CircleError::CircleNotFound(slug.clone()))?;
        let removed = circle
            .peers
            .remove(peer_id)
            .ok_or_else(|| CircleError::PeerNotFound {
                circle_id: slug.clone(),
                peer_id: peer_id.to_string(),
            })?;
        self.bridges.retain(|b| {
            !((b.src_circle == slug && b.src_peer == peer_id)
                || (b.dst_circle == slug && b.dst_peer == peer_id))
        });
        Ok(removed)
    }

    /// Revoke an explicitly approved 5-tuple cross-circle bridge rule.
    pub fn remove_bridge_rule(
        &mut self,
        rule: &BridgeRule,
        actor: &Actor,
    ) -> Result<bool, CircleError> {
        require_human(actor, "remove_bridge_rule")?;
        let _ = parse_circle_id(&rule.src_circle)?;
        let _ = parse_circle_id(&rule.dst_circle)?;
        if !is_valid_peer_id(&rule.src_peer) || !is_valid_peer_id(&rule.dst_peer) {
            return Err(CircleError::InvalidBridgeRule(
                "src_peer and dst_peer must be valid peer identifiers".to_string(),
            ));
        }
        let before = self.bridges.len();
        self.bridges.retain(|b| b != rule);
        Ok(self.bridges.len() < before)
    }

    /// Reset any circle's `VpnSharePolicy` referencing `group_id` back to `Disabled`.
    pub fn clear_vpn_share_for_group(&mut self, group_id: &str) -> Vec<String> {
        let mut cleared = Vec::new();
        for (cid, circle) in &mut self.circles {
            if circle.vpn_share_policy.target_group_id() == Some(group_id) {
                circle.vpn_share_policy = VpnSharePolicy::Disabled;
                cleared.push(cid.clone());
            }
        }
        cleared
    }

    /// Authoritatively derive `CircleIsolationContext` for `MultiExitPlanner` from live circle state.
    pub fn build_isolation_context(
        &self,
        src_circle: Option<&str>,
        src_peer: Option<&str>,
        dst_circle: Option<&str>,
        dst_peer: Option<&str>,
        dst_port: Option<u16>,
    ) -> CircleIsolationContext {
        match (src_circle, dst_circle) {
            (Some(src), Some(dst)) if src == dst => {
                let Some(c) = self.circles.get(src) else {
                    return denied_iso("unknown_circle");
                };
                if !c.enabled {
                    return denied_iso("circle_disabled");
                }
                if let Some(sp) = src_peer
                    && !c.peers.get(sp).is_some_and(|p| p.online)
                {
                    return denied_iso("unknown_peer");
                }
                if let Some(dp) = dst_peer
                    && !c.peers.get(dp).is_some_and(|p| p.online)
                {
                    return denied_iso("unknown_peer");
                }
                CircleIsolationContext {
                    cross_circle_allowed: true,
                    ..CircleIsolationContext::default()
                }
            }
            (Some(src), Some(dst)) => {
                let Some(sc) = self.circles.get(src) else {
                    return denied_iso("unknown_circle");
                };
                if !sc.enabled {
                    return denied_iso("circle_disabled");
                }
                let Some(dc) = self.circles.get(dst) else {
                    return denied_iso("unknown_circle");
                };
                if !dc.enabled {
                    return denied_iso("target_circle_disabled");
                }
                if let (Some(sp), Some(dp), Some(port)) = (src_peer, dst_peer, dst_port)
                    && sc.peers.get(sp).is_some_and(|p| p.online)
                    && dc.peers.get(dp).is_some_and(|p| p.online)
                    && self.bridges.iter().any(|b| {
                        b.src_circle == src
                            && b.src_peer == sp
                            && b.dst_circle == dst
                            && b.dst_peer == dp
                            && b.dst_port == port
                    })
                {
                    CircleIsolationContext {
                        cross_circle_allowed: true,
                        cross_circle_reason: Some("bridge_rule_matched".to_string()),
                        ..CircleIsolationContext::default()
                    }
                } else {
                    denied_iso("cross_circle_hard_isolated")
                }
            }
            (Some(src), None) => {
                if let Some(sp) = src_peer {
                    return match self.evaluate_vpn_share_egress(src, sp) {
                        VpnShareVerdict::Allowed {
                            target_group_id, ..
                        } => CircleIsolationContext {
                            vpn_share_target_group: Some(target_group_id),
                            ..CircleIsolationContext::default()
                        },
                        VpnShareVerdict::Denied { reason, .. } => CircleIsolationContext {
                            vpn_share_denied_reason: Some(reason.to_string()),
                            ..CircleIsolationContext::default()
                        },
                    };
                }
                let Some(c) = self.circles.get(src) else {
                    return denied_vpn("unknown_circle");
                };
                if !c.enabled {
                    return denied_vpn("circle_disabled");
                }
                match c.vpn_share_policy.target_group_id() {
                    Some(gid) => CircleIsolationContext {
                        vpn_share_target_group: Some(gid.to_string()),
                        ..CircleIsolationContext::default()
                    },
                    None => denied_vpn("vpn_share_disabled"),
                }
            }
            _ => CircleIsolationContext::default(),
        }
    }
}

fn denied_iso(reason: &str) -> CircleIsolationContext {
    CircleIsolationContext {
        cross_circle_allowed: false,
        cross_circle_reason: Some(reason.to_string()),
        ..CircleIsolationContext::default()
    }
}

fn denied_vpn(reason: &str) -> CircleIsolationContext {
    CircleIsolationContext {
        vpn_share_denied_reason: Some(reason.to_string()),
        ..CircleIsolationContext::default()
    }
}
