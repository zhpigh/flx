//! Per-circle hard-isolated Exit Node selection and automatic failover engine.
//!
//! Enforces strict circle boundaries against live [`CircleManager`] state:
//! - Only online, non-revoked, healthy exit nodes registered inside the SAME circle
//!   with compatible `ExitOnly` / `FullSubSync` [`VpnSharePolicy`] are eligible.
//! - Zero cross-circle exit leakage: an exit node in `work` can NEVER be selected for
//!   `personal`, even when all `personal` exits are offline or revoked (fail-closed).
//! - Revoked exit devices are permanently disqualified from selection even if still online.

use flx_core::VecMap;
use std::collections::VecDeque;
use std::net::Ipv4Addr;

use flx_core::{Actor, is_valid_identifier_slug, is_valid_peer_id};

use crate::circle::manager::{CircleManager, parse_circle_id, require_human, sanitize_err_snippet};
use crate::circle::{
    CircleError, CircleExitCandidate, CircleExitVerdict, ExitDenyReason, ExitFailoverEvent,
    ExitFailoverReason, VpnSharePolicy,
};

/// Bounded failover audit history per [`CircleExitFailover`] instance.
pub const MAX_EXIT_FAILOVER_EVENTS: usize = 256;

/// Stateful per-circle Exit Node failover coordinator backed by live [`CircleManager`] truth.
#[derive(Debug, Clone, Default)]
pub struct CircleExitFailover {
    exits_by_circle: VecMap<String, VecMap<String, CircleExitCandidate>>,
    active_by_circle: VecMap<String, String>,
    events: VecDeque<ExitFailoverEvent>,
}

impl CircleExitFailover {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register or update an exit node strictly inside `circle_id` (human-only).
    pub fn register_exit_node(
        &mut self,
        circles: &CircleManager,
        circle_id: &str,
        peer_id: &str,
        share_policy: VpnSharePolicy,
        priority: u16,
        actor: &Actor,
    ) -> Result<CircleExitCandidate, CircleError> {
        require_human(actor, "register_exit_node")?;
        let slug = parse_circle_id(circle_id)?;
        if !is_valid_peer_id(peer_id) {
            return Err(CircleError::InvalidPeerId(sanitize_err_snippet(peer_id)));
        }
        let Some(gid) = share_policy.target_group_id() else {
            return Err(CircleError::InvalidTargetGroupId("disabled".to_string()));
        };
        if !is_valid_identifier_slug(gid) {
            return Err(CircleError::InvalidTargetGroupId(sanitize_err_snippet(gid)));
        }
        let circle = circles
            .get_circle(&slug)
            .ok_or_else(|| CircleError::CircleNotFound(slug.clone()))?;
        if !circle.peers.iter().any(|p| p.peer_id == peer_id) {
            return Err(peer_not_found(&slug, peer_id));
        }

        let bucket = self.exits_by_circle.entry(slug.clone()).or_default();
        if bucket.get(peer_id).is_some_and(|c| c.revoked) {
            return Err(peer_not_found(&slug, peer_id));
        }
        let candidate = CircleExitCandidate {
            circle_id: slug,
            peer_id: peer_id.to_string(),
            share_policy,
            priority,
            rtt_ms: 0,
            healthy: true,
            revoked: false,
        };
        bucket.insert(peer_id.to_string(), candidate.clone());
        Ok(candidate)
    }

    /// Permanently revoke an exit node inside `circle_id` (human-only).
    pub fn revoke_exit_node(
        &mut self,
        circle_id: &str,
        peer_id: &str,
        actor: &Actor,
    ) -> Result<CircleExitCandidate, CircleError> {
        require_human(actor, "revoke_exit_node")?;
        let slug = parse_circle_id(circle_id)?;
        if !is_valid_peer_id(peer_id) {
            return Err(CircleError::InvalidPeerId(sanitize_err_snippet(peer_id)));
        }
        let cand = self.get_candidate_mut(&slug, peer_id)?;
        cand.revoked = true;
        cand.healthy = false;
        Ok(cand.clone())
    }

    /// Update live health probe status & RTT for a registered exit node inside `circle_id`.
    pub fn set_exit_health(
        &mut self,
        circle_id: &str,
        peer_id: &str,
        healthy: bool,
        rtt_ms: u32,
    ) -> Result<CircleExitCandidate, CircleError> {
        let slug = parse_circle_id(circle_id)?;
        let cand = self.get_candidate_mut(&slug, peer_id)?;
        if !cand.revoked {
            cand.healthy = healthy;
        }
        cand.rtt_ms = rtt_ms;
        Ok(cand.clone())
    }

    /// Resolve the active exit node for `(circle_id, requester_peer_id)` or automatically fail
    /// over to the highest-priority healthy, online, non-revoked exit node in the SAME circle.
    pub fn resolve_or_failover(
        &mut self,
        circles: &CircleManager,
        circle_id: &str,
        requester_peer_id: &str,
    ) -> CircleExitVerdict {
        let Some(circle) = circles.get_circle(circle_id) else {
            return self.fail_closed(circle_id, ExitDenyReason::UnknownCircle);
        };
        if !circle.enabled {
            return self.fail_closed(circle_id, ExitDenyReason::CircleDisabled);
        }
        let Some(group) = circle.vpn_share_policy.target_group_id() else {
            return self.fail_closed(circle_id, ExitDenyReason::VpnShareDisabled);
        };
        if !circle
            .peers
            .iter()
            .any(|p| p.peer_id == requester_peer_id && p.online)
        {
            return self.fail_closed(circle_id, ExitDenyReason::RequesterNotAuthorized);
        }

        let online: VecMap<&str, Ipv4Addr> = circle
            .peers
            .iter()
            .filter(|p| p.online)
            .map(|p| (p.peer_id.as_str(), p.virtual_ip))
            .collect();

        // Strictly read ONLY `circle_id`'s bucket; other circles are structurally unreachable.
        let Some(bucket) = self.exits_by_circle.get(circle_id) else {
            return self.fail_closed(circle_id, ExitDenyReason::NoHealthyExitInCircle);
        };

        let is_circle_healthy = |c: &CircleExitCandidate| -> Option<Ipv4Addr> {
            let ok = c.circle_id == circle_id
                && !c.revoked
                && c.healthy
                && c.share_policy.target_group_id() == Some(group);
            ok.then(|| online.get(c.peer_id.as_str()).copied())
                .flatten()
        };
        let eligible = |c: &CircleExitCandidate| -> Option<Ipv4Addr> {
            (c.peer_id != requester_peer_id)
                .then(|| is_circle_healthy(c))
                .flatten()
        };

        let prev = self.active_by_circle.get(circle_id).cloned();
        let mut reason = ExitFailoverReason::PeerOfflineOrRemoved;
        let mut preserve_active = false;
        if let Some(prev_id) = prev.as_deref()
            && let Some(prev_cand) = bucket.get(prev_id)
        {
            if let Some(vip) = eligible(prev_cand) {
                return selected(
                    circle_id,
                    prev_cand,
                    vip,
                    &circle.vpn_share_policy,
                    group,
                    None,
                );
            }
            if prev_id == requester_peer_id && is_circle_healthy(prev_cand).is_some() {
                preserve_active = true;
            } else {
                reason = diagnose(prev_cand, &online, group);
            }
        } else if prev.is_none()
            && bucket
                .get(requester_peer_id)
                .is_some_and(|c| is_circle_healthy(c).is_some())
        {
            preserve_active = true;
        }

        let mut ranked: Vec<(&CircleExitCandidate, Ipv4Addr)> = bucket
            .values()
            .filter_map(|c| eligible(c).map(|vip| (c, vip)))
            .collect();
        flx_core::compact_sort_by(&mut ranked, |(a, _), (b, _)| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| a.rtt_ms.cmp(&b.rtt_ms))
                .then_with(|| a.peer_id.cmp(&b.peer_id))
        });

        let Some((best, vip)) = ranked.first().copied() else {
            if preserve_active {
                return CircleExitVerdict::NoAvailableExit {
                    circle_id: circle_id.to_string(),
                    reason: ExitDenyReason::NoHealthyExitInCircle,
                    cleared_previous_exit: None,
                };
            }
            return self.fail_closed(circle_id, ExitDenyReason::NoHealthyExitInCircle);
        };
        let best_clone = best.clone();
        if preserve_active {
            return selected(
                circle_id,
                &best_clone,
                vip,
                &circle.vpn_share_policy,
                group,
                None,
            );
        }
        self.active_by_circle
            .insert(circle_id.to_string(), best_clone.peer_id.clone());

        let switched_from = prev.filter(|p| p != &best_clone.peer_id);
        if let Some(from_peer_id) = switched_from.as_ref() {
            if self.events.len() >= MAX_EXIT_FAILOVER_EVENTS {
                self.events.pop_front();
            }
            self.events.push_back(ExitFailoverEvent {
                circle_id: circle_id.to_string(),
                from_peer_id: from_peer_id.clone(),
                to_peer_id: best_clone.peer_id.clone(),
                reason,
            });
        }
        selected(
            circle_id,
            &best_clone,
            vip,
            &circle.vpn_share_policy,
            group,
            switched_from,
        )
    }

    pub fn active_exit_for(&self, circle_id: &str) -> Option<&str> {
        self.active_by_circle.get(circle_id).map(String::as_str)
    }

    pub fn failover_events(&self) -> Vec<ExitFailoverEvent> {
        self.events.iter().cloned().collect()
    }

    fn get_candidate_mut(
        &mut self,
        slug: &str,
        peer_id: &str,
    ) -> Result<&mut CircleExitCandidate, CircleError> {
        self.exits_by_circle
            .get_mut(slug)
            .and_then(|b| b.get_mut(peer_id))
            .ok_or_else(|| peer_not_found(slug, peer_id))
    }

    fn fail_closed(&mut self, circle_id: &str, reason: ExitDenyReason) -> CircleExitVerdict {
        CircleExitVerdict::NoAvailableExit {
            circle_id: circle_id.to_string(),
            reason,
            cleared_previous_exit: self.active_by_circle.remove(circle_id),
        }
    }
}

fn peer_not_found(circle_id: &str, peer_id: &str) -> CircleError {
    CircleError::PeerNotFound {
        circle_id: circle_id.to_string(),
        peer_id: peer_id.to_string(),
    }
}

fn diagnose(
    cand: &CircleExitCandidate,
    online: &VecMap<&str, Ipv4Addr>,
    group: &str,
) -> ExitFailoverReason {
    if cand.revoked {
        ExitFailoverReason::ExitRevoked
    } else if !online.contains_key(cand.peer_id.as_str()) {
        ExitFailoverReason::PeerOfflineOrRemoved
    } else if !cand.healthy {
        ExitFailoverReason::ExitUnhealthy
    } else if cand.share_policy.target_group_id() != Some(group) {
        ExitFailoverReason::PolicyIncompatible
    } else {
        ExitFailoverReason::PeerOfflineOrRemoved
    }
}

fn selected(
    circle_id: &str,
    cand: &CircleExitCandidate,
    vip: Ipv4Addr,
    circle_policy: &VpnSharePolicy,
    target_group_id: &str,
    previous_exit_peer_id: Option<String>,
) -> CircleExitVerdict {
    let exposes = circle_policy.exposes_subscription_secrets()
        && cand.share_policy.exposes_subscription_secrets();
    CircleExitVerdict::Selected {
        circle_id: circle_id.to_string(),
        exit_peer_id: cand.peer_id.clone(),
        exit_virtual_ip: vip,
        target_group_id: target_group_id.to_string(),
        mode: if exposes {
            "full_sub_sync"
        } else {
            "exit_only"
        },
        exposes_subscription_secrets: exposes,
        failover_occurred: previous_exit_peer_id.is_some(),
        previous_exit_peer_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circle::PERSONAL_CIRCLE_ID;

    #[test]
    fn revoked_and_ai_actor_guards_enforced() {
        let owner = Actor::Human("owner".to_string());
        let ai = Actor::Ai("bot".to_string());
        let mut circles = CircleManager::with_seed([5u8; 32]);
        circles
            .add_peer(PERSONAL_CIRCLE_ID, "p-client", "phone", &owner)
            .unwrap();
        circles
            .add_peer(PERSONAL_CIRCLE_ID, "p-exit", "mac", &owner)
            .unwrap();
        let pol = VpnSharePolicy::ExitOnly {
            target_group_id: "ai-line".to_string(),
        };
        circles
            .set_vpn_share_policy(PERSONAL_CIRCLE_ID, pol.clone(), &owner)
            .unwrap();

        let mut fo = CircleExitFailover::new();
        assert!(matches!(
            fo.register_exit_node(&circles, PERSONAL_CIRCLE_ID, "p-exit", pol.clone(), 1, &ai),
            Err(CircleError::HumanActorRequired("register_exit_node"))
        ));
        fo.register_exit_node(
            &circles,
            PERSONAL_CIRCLE_ID,
            "p-exit",
            pol.clone(),
            1,
            &owner,
        )
        .unwrap();
        assert_eq!(
            fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-client")
                .exit_peer_id(),
            Some("p-exit")
        );

        fo.revoke_exit_node(PERSONAL_CIRCLE_ID, "p-exit", &owner)
            .unwrap();
        assert_eq!(
            fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-client"),
            CircleExitVerdict::NoAvailableExit {
                circle_id: PERSONAL_CIRCLE_ID.to_string(),
                reason: ExitDenyReason::NoHealthyExitInCircle,
                cleared_previous_exit: Some("p-exit".to_string()),
            }
        );
        // Revoked peer cannot silently re-register or return to health.
        let _ = fo.set_exit_health(PERSONAL_CIRCLE_ID, "p-exit", true, 5);
        assert!(
            !fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-client")
                .is_selected()
        );
    }
}
