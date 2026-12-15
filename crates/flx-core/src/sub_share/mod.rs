//! Sovereign mesh subscription sharing, approval & revocation store (`flx-core`).

pub mod io;
pub mod types;

use std::collections::BTreeMap;

use crate::config::subscription::SubscriptionMeta;
use crate::config::{OutboundNode, OutboundProtocol, sanitize_control_text};
use crate::safety::GuardrailError;

pub use io::{
    load_sub_share_store_with_recovery, save_sub_share_store_atomic, seal_full_sync_bundle,
    unseal_full_sync_bundle,
};
pub use types::{
    MAX_SUB_SHARE_GRANTS, MAX_SUB_SHARE_REQUESTS, SharedNodeDeliverable, SubShareDeliveryView,
    SubShareGrantView, SubShareMode, SubShareRequestState, SubShareRequestView,
    SubShareRevokeOutcome, SubSummaryView,
};
use types::{SubShareGrantRecord, SubShareRequestRecord};

/// Stateful sovereign subscription sharing store (requests + active grants).
#[derive(Debug, Default, Clone)]
pub struct SubShareStore {
    pub(crate) next_seq: u64,
    pub(crate) requests: Vec<SubShareRequestRecord>,
    pub(crate) grants: Vec<SubShareGrantRecord>,
}

impl SubShareStore {
    /// Build redacted `SubSummaryView` list for a paired peer (ZERO URL/Token/password).
    pub fn build_summaries(
        &self,
        subs: &[SubscriptionMeta],
        nodes: &[OutboundNode],
        peer_id: &str,
        is_own_device: bool,
    ) -> Vec<SubSummaryView> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for s in subs {
            counts.insert(s.group.clone(), s.node_count);
        }
        for n in nodes {
            if let Some(ref g) = n.group
                && !g.trim().is_empty()
            {
                let entry = counts.entry(g.clone()).or_insert(0);
                let actual = nodes
                    .iter()
                    .filter(|x| x.group.as_deref() == Some(g.as_str()))
                    .count();
                *entry = (*entry).max(actual);
            }
        }
        counts
            .into_iter()
            .map(|(group, node_count)| {
                let shared_mode = self
                    .grants
                    .iter()
                    .find(|g| g.peer_id == peer_id && g.group == group)
                    .map(|g| g.mode);
                SubSummaryView {
                    group,
                    node_count,
                    auto_sync_eligible: is_own_device,
                    shared_mode,
                }
            })
            .collect()
    }

    pub fn list_requests(&self) -> Vec<SubShareRequestView> {
        self.requests
            .iter()
            .map(SubShareRequestRecord::to_view)
            .collect()
    }

    pub fn list_grants(&self) -> Vec<SubShareGrantView> {
        self.grants
            .iter()
            .map(SubShareGrantRecord::to_view)
            .collect()
    }

    /// Create a subscription share request from a paired peer.
    pub fn create_request(
        &mut self,
        requester_peer_id: &str,
        group: &str,
        is_own_device: bool,
        now_unix: u64,
    ) -> Result<SubShareRequestView, GuardrailError> {
        let (clean_peer, _) = sanitize_control_text(requester_peer_id);
        let (clean_group, _) = sanitize_control_text(group);
        if clean_peer.is_empty() || clean_peer.len() > 160 {
            return Err(GuardrailError::invalid_argument(
                "peer_id",
                "invalid peer_id",
            ));
        }
        if clean_group.is_empty() || clean_group.len() > 128 {
            return Err(GuardrailError::invalid_argument("group", "invalid group"));
        }
        if let Some(existing) = self.requests.iter().find(|r| {
            r.requester_peer_id == clean_peer
                && r.group == clean_group
                && r.state == SubShareRequestState::Pending
        }) {
            return Ok(existing.to_view());
        }
        if self.requests.len() >= MAX_SUB_SHARE_REQUESTS {
            self.requests.remove(0);
        }
        self.next_seq = self.next_seq.saturating_add(1);
        let req = SubShareRequestRecord {
            request_id: format!("subreq-{}-{now_unix}", self.next_seq),
            requester_peer_id: clean_peer,
            group: clean_group,
            is_own_device,
            state: SubShareRequestState::Pending,
            mode: None,
            created_at_unix: now_unix,
            updated_at_unix: now_unix,
        };
        let view = req.to_view();
        self.requests.push(req);
        Ok(view)
    }

    /// Owner approves (`nodes_only` / `full`) or rejects (`reject`) a pending subscription sync request.
    pub fn respond_request(
        &mut self,
        request_id: &str,
        mode: SubShareMode,
        subs: &[SubscriptionMeta],
        nodes: &[OutboundNode],
        owner_seal_key: &[u8; 32],
        now_unix: u64,
    ) -> Result<SubShareDeliveryView, GuardrailError> {
        let idx = self
            .requests
            .iter()
            .position(|r| r.request_id == request_id)
            .ok_or_else(|| GuardrailError::not_found(request_id))?;
        if self.requests[idx].state != SubShareRequestState::Pending {
            return Err(GuardrailError::conflict(
                "subscription share request is no longer pending",
            ));
        }

        let peer_id = self.requests[idx].requester_peer_id.clone();
        let group = self.requests[idx].group.clone();
        let is_own_device = self.requests[idx].is_own_device;

        self.requests[idx].mode = Some(mode);
        self.requests[idx].updated_at_unix = now_unix;

        if mode == SubShareMode::Reject {
            self.requests[idx].state = SubShareRequestState::Rejected;
            return Ok(SubShareDeliveryView {
                request: self.requests[idx].to_view(),
                grant: None,
                delivered_nodes: Vec::new(),
                url_stripped: true,
                subscription_url_included: false,
                encrypted_sync_bundle: None,
            });
        }

        let delivered_nodes: Vec<SharedNodeDeliverable> = nodes
            .iter()
            .filter(|n| n.group.as_deref() == Some(group.as_str()))
            .filter(|n| {
                !matches!(
                    n.protocol,
                    OutboundProtocol::Direct | OutboundProtocol::Reject
                )
            })
            .map(|n| SharedNodeDeliverable::from_outbound_node_stripped(n, &group))
            .collect();
        let delivered_names: Vec<String> = delivered_nodes.iter().map(|n| n.name.clone()).collect();

        let (state, url_stripped, sub_url_included, encrypted_bundle) = match mode {
            SubShareMode::NodesOnly => (SubShareRequestState::ApprovedNodesOnly, true, false, None),
            SubShareMode::Full => {
                let raw_url = subs
                    .iter()
                    .find(|s| s.group == group)
                    .map(SubscriptionMeta::fetch_url)
                    .unwrap_or("");
                let bundle = seal_full_sync_bundle(owner_seal_key, &peer_id, &group, raw_url)?;
                (
                    SubShareRequestState::ApprovedFull,
                    false,
                    true,
                    Some(bundle),
                )
            }
            SubShareMode::Reject => unreachable!(),
        };
        self.requests[idx].state = state;

        self.grants
            .retain(|g| !(g.peer_id == peer_id && g.group == group));
        if self.grants.len() >= MAX_SUB_SHARE_GRANTS {
            self.grants.remove(0);
        }
        self.next_seq = self.next_seq.saturating_add(1);
        let grant = SubShareGrantRecord {
            grant_id: format!("subgrant-{}-{now_unix}", self.next_seq),
            peer_id,
            group,
            mode,
            is_own_device,
            delivered_node_names: delivered_names,
            url_stripped,
            subscription_url_included: sub_url_included,
            granted_at_unix: now_unix,
        };
        let grant_view = grant.to_view();
        self.grants.push(grant);

        Ok(SubShareDeliveryView {
            request: self.requests[idx].to_view(),
            grant: Some(grant_view),
            delivered_nodes,
            url_stripped,
            subscription_url_included: sub_url_included,
            encrypted_sync_bundle: encrypted_bundle,
        })
    }

    /// Revoke active grant(s) by `grant_id` or `(peer_id, optional group)` and clear delivered records.
    pub fn revoke(
        &mut self,
        grant_id: Option<&str>,
        peer_id: Option<&str>,
        group: Option<&str>,
        now_unix: u64,
    ) -> Result<SubShareRevokeOutcome, GuardrailError> {
        if grant_id.is_none() && peer_id.is_none() {
            return Err(GuardrailError::invalid_argument(
                "grant_id",
                "grant_id or peer_id is required to revoke subscription share",
            ));
        }
        let mut revoked_ids = Vec::new();
        let mut cleared_nodes = 0usize;
        let mut revoked_pairs = Vec::new();

        self.grants.retain(|g| {
            let matches_grant = grant_id.is_some_and(|id| g.grant_id == id);
            let matches_peer =
                peer_id.is_some_and(|p| g.peer_id == p && group.is_none_or(|grp| g.group == grp));
            if matches_grant || matches_peer {
                revoked_ids.push(g.grant_id.clone());
                cleared_nodes = cleared_nodes.saturating_add(g.delivered_node_names.len());
                revoked_pairs.push((g.peer_id.clone(), g.group.clone()));
                false
            } else {
                true
            }
        });

        if revoked_ids.is_empty() {
            return Err(GuardrailError::not_found(
                grant_id.or(peer_id).unwrap_or("grant"),
            ));
        }
        for req in &mut self.requests {
            if revoked_pairs
                .iter()
                .any(|(p, grp)| req.requester_peer_id == *p && req.group == *grp)
            {
                req.state = SubShareRequestState::Revoked;
                req.updated_at_unix = now_unix;
            }
        }
        Ok(SubShareRevokeOutcome {
            revoked_grant_ids: revoked_ids,
            cleared_delivered_nodes_count: cleared_nodes,
            remaining_grants_count: self.grants.len(),
        })
    }

    /// Revoke all grants & mark requests revoked when a peer is forgotten (`mesh.forget`).
    pub fn revoke_all_for_peer(&mut self, peer_id: &str, now_unix: u64) -> usize {
        let before = self.grants.len();
        self.grants.retain(|g| g.peer_id != peer_id);
        for req in &mut self.requests {
            if req.requester_peer_id == peer_id
                && !matches!(req.state, SubShareRequestState::Rejected)
            {
                req.state = SubShareRequestState::Revoked;
                req.updated_at_unix = now_unix;
            }
        }
        before - self.grants.len()
    }
}
