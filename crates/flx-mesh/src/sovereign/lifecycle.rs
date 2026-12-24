//! 3-state trusted peer lifecycle transitions (`PendingApproval` -> `Connected` <-> `Disconnected` / `forget`)
//! and synchronized runtime updates for `MeshEngine` + `LiquidMeshEngine` + `PortExposureAcl`.

use flx_core::GuardrailError;

use crate::identity::{MeshNetworkConfig, PublicPeerIdentity, UniversalMeshProvider, decode_hex};
use crate::liquid::{EgressAdvertisement, LiquidPeerNode};
use crate::sovereign::SovereignPairManager;
use crate::sovereign::types::{
    MAX_TRUSTED_PEERS, PeerLifecycleState, PendingPairRequestView, TrustedPeerRecord,
    TrustedPeerView,
};
use crate::{MeshEngine, MeshLinkTruth, MeshPeerRecord};

impl SovereignPairManager {
    /// Human-only approval: promotes `PendingApproval` -> `Connected` permanent trust record.
    pub fn approve_pending(
        &mut self,
        request_id_or_peer: &str,
        is_own_device: bool,
        net: &MeshNetworkConfig,
        now_unix: u64,
    ) -> Result<TrustedPeerView, GuardrailError> {
        let idx = self
            .pending
            .iter()
            .position(|r| r.request_id == request_id_or_peer || r.peer_id == request_id_or_peer)
            .ok_or_else(|| GuardrailError::not_found(request_id_or_peer))?;
        if self.trusted.len() >= MAX_TRUSTED_PEERS {
            return Err(GuardrailError::conflict("trusted peer capacity reached"));
        }
        let req = self.pending.remove(idx);
        let pub_bytes = decode_hex(&req.pubkey_hex).unwrap_or_default();
        let rec = TrustedPeerRecord {
            peer_id: req.peer_id.clone(),
            pubkey_hex: req.pubkey_hex,
            pubkey_fingerprint: req.pubkey_fingerprint,
            device_name: req.device_name,
            virtual_ip: net.derive_virtual_ip(&pub_bytes),
            is_own_device,
            lifecycle_state: PeerLifecycleState::Connected,
            egress_allowed: true,
            trusted_at_unix: now_unix,
            last_connected_unix: Some(now_unix),
            last_disconnected_unix: None,
        };
        let view = rec.to_view();
        self.trusted.insert(rec.peer_id.clone(), rec);
        self.persist_if_configured()
            .map_err(|e| GuardrailError::invalid_argument("persist", &e.to_string()))?;
        Ok(view)
    }

    /// Human-only rejection: removes pending request without granting trust.
    pub fn reject_pending(
        &mut self,
        request_id_or_peer: &str,
    ) -> Result<PendingPairRequestView, GuardrailError> {
        let idx = self
            .pending
            .iter()
            .position(|r| r.request_id == request_id_or_peer || r.peer_id == request_id_or_peer)
            .ok_or_else(|| GuardrailError::not_found(request_id_or_peer))?;
        let removed = self.pending.remove(idx);
        self.persist_if_configured()
            .map_err(|e| GuardrailError::invalid_argument("persist", &e.to_string()))?;
        Ok(removed.to_view())
    }

    /// Disconnect a trusted peer immediately (cuts egress/data; preserves permanent trust record).
    pub fn disconnect_peer(
        &mut self,
        peer_id: &str,
        now_unix: u64,
    ) -> Result<TrustedPeerView, GuardrailError> {
        let rec = self
            .trusted
            .get_mut(peer_id)
            .ok_or_else(|| GuardrailError::not_found(peer_id))?;
        rec.lifecycle_state = PeerLifecycleState::Disconnected;
        rec.egress_allowed = false;
        rec.last_disconnected_unix = Some(now_unix);
        let view = rec.to_view();
        self.persist_if_configured()
            .map_err(|e| GuardrailError::invalid_argument("persist", &e.to_string()))?;
        Ok(view)
    }

    /// Reconnect a previously trusted `Disconnected` peer without re-scanning any code.
    pub fn reconnect_peer(
        &mut self,
        peer_id: &str,
        now_unix: u64,
    ) -> Result<TrustedPeerView, GuardrailError> {
        let rec = self
            .trusted
            .get_mut(peer_id)
            .ok_or_else(|| GuardrailError::not_found(peer_id))?;
        rec.lifecycle_state = PeerLifecycleState::Connected;
        rec.egress_allowed = true;
        rec.last_connected_unix = Some(now_unix);
        let view = rec.to_view();
        self.persist_if_configured()
            .map_err(|e| GuardrailError::invalid_argument("persist", &e.to_string()))?;
        Ok(view)
    }

    /// Permanently revoke trust key and delete trusted peer record (`mesh.forget`).
    pub fn forget_peer(&mut self, peer_id: &str) -> Result<TrustedPeerView, GuardrailError> {
        let removed = self
            .trusted
            .remove(peer_id)
            .ok_or_else(|| GuardrailError::not_found(peer_id))?;
        self.persist_if_configured()
            .map_err(|e| GuardrailError::invalid_argument("persist", &e.to_string()))?;
        Ok(removed.to_view())
    }
}

impl MeshEngine {
    /// Export this device's permanent 3-form pairing credential (`pair_link`, `qr_payload`, `short_code`).
    pub fn export_permanent_pairing(
        &self,
        relay_override: Option<&str>,
    ) -> Result<crate::sovereign::PermanentPairingView, GuardrailError> {
        self.sovereign
            .export_permanent_view(&self.identity, relay_override)
    }

    /// Rotate this device's permanent pairing credential without affecting any trusted peer.
    pub fn regenerate_permanent_pairing(
        &mut self,
        relay_override: Option<&str>,
        now_unix: u64,
    ) -> Result<crate::sovereign::PermanentPairingView, GuardrailError> {
        self.sovereign
            .regenerate(&self.identity, relay_override, now_unix)
    }

    /// Verify a presented permanent code and enqueue a first-time `PendingApproval` request.
    pub fn submit_permanent_pair_request(
        &mut self,
        presented_code: &str,
        peer_pubkey_hex: &str,
        device_name: &str,
        now_unix: u64,
    ) -> Result<PendingPairRequestView, GuardrailError> {
        self.sovereign.submit_pair_request(
            &self.identity,
            presented_code,
            peer_pubkey_hex,
            device_name,
            now_unix,
        )
    }

    /// Synchronize a `TrustedPeerView` into live `MeshEngine` peers, `LiquidMeshEngine`, and `PortExposureAcl`.
    pub fn sync_trusted_peer_runtime(&mut self, peer: &TrustedPeerView) {
        match peer.lifecycle_state {
            PeerLifecycleState::Connected => {
                self.upsert_peer(MeshPeerRecord {
                    identity: PublicPeerIdentity {
                        node_id: peer.peer_id.clone(),
                        pubkey_hex: peer.pubkey_hex.clone(),
                        pubkey_fingerprint: peer.pubkey_fingerprint.clone(),
                        hostname: peer.device_name.clone(),
                        virtual_ip: peer.virtual_ip,
                        provider: UniversalMeshProvider::FlxNative,
                    },
                    endpoints: Vec::new(),
                    link_truth: MeshLinkTruth::Connecting,
                    last_rtt_ms: None,
                    advertised_subnets: Vec::new(),
                });
                self.liquid.upsert_peer(LiquidPeerNode {
                    node_id: peer.peer_id.clone(),
                    pubkey_verified: true,
                    egress: EgressAdvertisement::offline(),
                });
                let fixed_ip = self
                    .ipam
                    .allocate_or_get(&peer.peer_id, &peer.pubkey_fingerprint)
                    .map(|a| a.ip)
                    .ok()
                    .or(match peer.virtual_ip {
                        std::net::IpAddr::V4(v4) => Some(v4),
                        std::net::IpAddr::V6(_) => None,
                    });
                if let Some(ip) = fixed_ip {
                    let _ = self.magic_dns.register_trusted_peer(
                        &peer.peer_id,
                        &peer.device_name,
                        ip,
                        true,
                    );
                }
                self.subnet_guard.set_peer_trusted(&peer.peer_id, true);
            }
            PeerLifecycleState::Disconnected => {
                // Immediately sever live egress, MagicDNS & subnet routing while preserving trust & IP pin.
                self.liquid.remove_peer(&peer.peer_id);
                self.magic_dns.set_peer_connected(&peer.peer_id, false);
                self.subnet_guard.set_peer_trusted(&peer.peer_id, false);
                if let Some(existing) = self.peers.get_mut(&peer.peer_id) {
                    existing.link_truth = MeshLinkTruth::Offline;
                }
            }
            PeerLifecycleState::PendingApproval => {}
        }
    }

    /// Approve a pending pairing request and immediately admit it into live mesh + liquid graph.
    pub fn approve_pending_peer(
        &mut self,
        request_id_or_peer: &str,
        is_own_device: bool,
        now_unix: u64,
    ) -> Result<TrustedPeerView, GuardrailError> {
        let net = self.network.clone();
        let view =
            self.sovereign
                .approve_pending(request_id_or_peer, is_own_device, &net, now_unix)?;
        self.sync_trusted_peer_runtime(&view);
        Ok(view)
    }

    /// Disconnect a trusted peer (cuts data & egress borrow immediately; keeps permanent trust).
    pub fn disconnect_trusted_peer(
        &mut self,
        peer_id: &str,
        now_unix: u64,
    ) -> Result<TrustedPeerView, GuardrailError> {
        let view = self.sovereign.disconnect_peer(peer_id, now_unix)?;
        self.sync_trusted_peer_runtime(&view);
        Ok(view)
    }

    /// Reconnect a previously trusted peer with zero re-scanning.
    pub fn reconnect_trusted_peer(
        &mut self,
        peer_id: &str,
        now_unix: u64,
    ) -> Result<TrustedPeerView, GuardrailError> {
        let view = self.sovereign.reconnect_peer(peer_id, now_unix)?;
        self.sync_trusted_peer_runtime(&view);
        Ok(view)
    }

    /// Permanently forget a trusted peer: revokes trust record, live peer, liquid graph & port ACL.
    pub fn forget_trusted_peer(
        &mut self,
        peer_id: &str,
    ) -> Result<TrustedPeerView, GuardrailError> {
        let view = self.sovereign.forget_peer(peer_id)?;
        self.remove_peer(&view.peer_id);
        self.liquid.remove_peer(&view.peer_id);
        self.acl.revoke_peer(&view.peer_id);
        self.magic_dns.forget_peer(&view.peer_id);
        self.ipam.release_peer(&view.peer_id);
        self.subnet_guard.purge_peer_routes(&view.peer_id);
        Ok(view)
    }
}
