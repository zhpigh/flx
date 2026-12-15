//! Types and RSI #06 `Serialize`-only wire views for Wave 18A permanent device pairing
//! and 3-state sovereign mesh lifecycle (`PendingApproval` / `Connected` / `Disconnected`).

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

pub const MAX_PENDING_PAIR_REQUESTS: usize = 64;
pub const MAX_TRUSTED_PEERS: usize = 256;

/// Lifecycle state of a paired or pending mesh device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerLifecycleState {
    PendingApproval,
    Connected,
    Disconnected,
}

impl PeerLifecycleState {
    pub const ALL: [Self; 3] = [Self::PendingApproval, Self::Connected, Self::Disconnected];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PendingApproval => "pending_approval",
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
        }
    }
}

/// Exported 3-form permanent pairing credential view (RSI #06 `Serialize`-only).
/// Defaults to never expiring (`never_expires: true`, `expires_at: 0`).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct PermanentPairingView {
    pub device_node_id: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub relay_url: String,
    pub uri: String,
    pub pair_link: String,
    pub qr_payload: String,
    pub short_code: String,
    pub token_fingerprint_sha256: String,
    pub routing_tag: String,
    pub pair_epoch: u64,
    pub never_expires: bool,
    pub expires_at: u64,
    pub ttl_secs: u64,
    pub zero_audit_plaintext: bool,
    pub auth_domain_separated: bool,
}

impl fmt::Debug for PermanentPairingView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PermanentPairingView")
            .field("device_node_id", &self.device_node_id)
            .field("pubkey_fingerprint", &self.pubkey_fingerprint)
            .field("relay_url", &self.relay_url)
            .field("pair_epoch", &self.pair_epoch)
            .field("never_expires", &self.never_expires)
            .field("token_fingerprint_sha256", &self.token_fingerprint_sha256)
            .field("uri", &"<redacted>")
            .field("short_code", &"<redacted>")
            .finish()
    }
}

/// Wire view of a first-time pairing request awaiting human approval (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PendingPairRequestView {
    pub request_id: String,
    pub peer_id: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub device_name: String,
    pub presented_code_kind: String,
    pub pair_epoch: u64,
    pub state: PeerLifecycleState,
    pub requested_at_unix: u64,
}

/// Wire view of a permanently trusted mesh peer (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TrustedPeerView {
    pub peer_id: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub device_name: String,
    pub virtual_ip: IpAddr,
    pub is_own_device: bool,
    pub lifecycle_state: PeerLifecycleState,
    pub egress_allowed: bool,
    pub trusted_at_unix: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_connected_unix: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_disconnected_unix: Option<u64>,
}

/// Internal local permanent identity & pairing secret (zeroized on Drop, redacted in Debug).
#[derive(Clone)]
pub(crate) struct PermanentPairingSecret {
    pub device_seed: [u8; 32],
    pub pair_token: [u8; 32],
    pub pair_epoch: u64,
    pub created_at_unix: u64,
    pub relay_url: String,
}

impl Drop for PermanentPairingSecret {
    fn drop(&mut self) {
        self.device_seed.zeroize();
        self.pair_token.zeroize();
    }
}

impl fmt::Debug for PermanentPairingSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PermanentPairingSecret")
            .field("device_seed", &"[REDACTED]")
            .field("pair_token", &"[REDACTED]")
            .field("pair_epoch", &self.pair_epoch)
            .field("relay_url", &self.relay_url)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct PendingPairRecord {
    pub request_id: String,
    pub peer_id: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub device_name: String,
    pub presented_code_kind: String,
    pub pair_epoch: u64,
    pub requested_at_unix: u64,
}

impl PendingPairRecord {
    pub fn to_view(&self) -> PendingPairRequestView {
        PendingPairRequestView {
            request_id: self.request_id.clone(),
            peer_id: self.peer_id.clone(),
            pubkey_hex: self.pubkey_hex.clone(),
            pubkey_fingerprint: self.pubkey_fingerprint.clone(),
            device_name: self.device_name.clone(),
            presented_code_kind: self.presented_code_kind.clone(),
            pair_epoch: self.pair_epoch,
            state: PeerLifecycleState::PendingApproval,
            requested_at_unix: self.requested_at_unix,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct TrustedPeerRecord {
    pub peer_id: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub device_name: String,
    pub virtual_ip: IpAddr,
    pub is_own_device: bool,
    pub lifecycle_state: PeerLifecycleState,
    pub egress_allowed: bool,
    pub trusted_at_unix: u64,
    pub last_connected_unix: Option<u64>,
    pub last_disconnected_unix: Option<u64>,
}

impl TrustedPeerRecord {
    pub fn to_view(&self) -> TrustedPeerView {
        TrustedPeerView {
            peer_id: self.peer_id.clone(),
            pubkey_hex: self.pubkey_hex.clone(),
            pubkey_fingerprint: self.pubkey_fingerprint.clone(),
            device_name: self.device_name.clone(),
            virtual_ip: self.virtual_ip,
            is_own_device: self.is_own_device,
            lifecycle_state: self.lifecycle_state,
            egress_allowed: self.egress_allowed,
            trusted_at_unix: self.trusted_at_unix,
            last_connected_unix: self.last_connected_unix,
            last_disconnected_unix: self.last_disconnected_unix,
        }
    }
}

/// Parsed representation of any of the 3 permanent pairing forms (`pair_link`, `qr_payload`, `short_code`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedPermanentCode {
    ShortCode(String),
    Uri {
        kind: &'static str,
        relay_url: String,
        pubkey_hex: String,
        pubkey_fingerprint: String,
        raw_token: Vec<u8>,
        short_code: Option<String>,
        token_fingerprint_hex: String,
        routing_tag_hex: String,
    },
}
