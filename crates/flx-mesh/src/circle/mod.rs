//! Sovereign multi-circle cryptographic hard-isolation engine (`Circle` primitive).
//!
//! Each circle holds:
//! - an independent zeroizing BLAKE3 root key (`root_key_id`, never shared across circles),
//! - a deterministic non-overlapping `100.64.<slot>.0/24` virtual subnet,
//! - an independent `<slug>.flx` MagicDNS suffix,
//! - fail-closed `IsolationPolicy::HardIsolated` cross-circle packet/DNS enforcement
//!   (overridable only by an explicit 5-tuple `BridgeRule`), and
//! - per-circle `VpnSharePolicy` (`Disabled` by default on every newly created circle).

pub mod crypto;
pub mod exit_failover;
mod isolation;
pub mod manager;
mod revocation;

use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use crypto::{
    CircleLocalSeed, CircleRootKey, MAX_CIRCLE_SLUG_LEN, MAX_CIRCLE_SUBNET_SLOT,
    MIN_CIRCLE_SUBNET_SLOT, PERSONAL_CIRCLE_SLOT, allocate_circle_subnet_slot,
    build_circle_peer_fqdn, circle_dns_suffix, circle_gateway_ip, circle_subnet_cidr,
    derive_circle_peer_ip, generate_entropy_32, generate_entropy_32_with, validate_circle_slug,
};
pub use exit_failover::{CircleExitFailover, MAX_EXIT_FAILOVER_EVENTS};
pub use manager::CircleManager;

/// Built-in default personal device circle identifier.
pub const PERSONAL_CIRCLE_ID: &str = "personal";
/// Default display name for the built-in personal circle.
pub const PERSONAL_CIRCLE_DISPLAY_NAME: &str = "My Devices";
/// Hard upper bound on sovereign circles per local node.
pub const MAX_CIRCLES: usize = 64;
/// Hard upper bound on peers per circle (`100.64.<slot>.2..=254`).
pub const MAX_PEERS_PER_CIRCLE: usize = 253;
/// Hard upper bound on explicit cross-circle bridge rules.
pub const MAX_BRIDGE_RULES: usize = 256;
/// Maximum byte length of a circle display name.
pub const MAX_CIRCLE_DISPLAY_NAME_LEN: usize = 64;

/// Errors returned by `CircleManager` operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CircleError {
    #[error("invalid circle_id '{0}': {1}")]
    InvalidCircleId(String, String),
    #[error("invalid display_name: {0}")]
    InvalidDisplayName(String),
    #[error("circle '{0}' already exists")]
    CircleAlreadyExists(String),
    #[error("circle '{0}' not found")]
    CircleNotFound(String),
    #[error("circle '{0}' is disabled")]
    CircleDisabled(String),
    #[error("peer '{peer_id}' not found in circle '{circle_id}'")]
    PeerNotFound { circle_id: String, peer_id: String },
    #[error("OS CSPRNG entropy failure: {0}")]
    EntropyFailure(String),
    #[error("circle capacity limit ({MAX_CIRCLES}) reached")]
    CircleLimitReached,
    #[error("no available 100.64.<slot>.0/24 subnet slots remaining")]
    SubnetExhausted,
    #[error("peer capacity limit ({MAX_PEERS_PER_CIRCLE}) reached in circle '{0}'")]
    PeerLimitReached(String),
    #[error("invalid peer_id '{0}'")]
    InvalidPeerId(String),
    #[error("invalid device name '{0}': {1}")]
    InvalidDeviceName(String, String),
    #[error("device slug '{slug}' already used by peer '{owner_peer_id}' in circle '{circle_id}'")]
    DeviceSlugConflict {
        circle_id: String,
        slug: String,
        owner_peer_id: String,
    },
    #[error("invalid target_group_id '{0}'")]
    InvalidTargetGroupId(String),
    #[error("invalid bridge rule: {0}")]
    InvalidBridgeRule(String),
    #[error("bridge rule capacity limit ({MAX_BRIDGE_RULES}) reached")]
    BridgeLimitReached,
    #[error("human actor required for circle mutation '{0}'")]
    HumanActorRequired(&'static str),
}

/// Cross-circle packet & DNS isolation policy (defaults strictly to `HardIsolated`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationPolicy {
    /// Zero cross-circle forwarding or DNS visibility unless explicitly bridged by `BridgeRule`.
    #[default]
    HardIsolated,
}

/// Per-circle VPN sharing policy (`Disabled` by default for every new circle).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum VpnSharePolicy {
    /// No VPN egress or subscription sharing (default for external & newly created circles).
    #[default]
    Disabled,
    /// Borrow egress exit only via `target_group_id` with zero subscription URL/credential exposure.
    ExitOnly { target_group_id: String },
    /// Synchronize full subscription group via `target_group_id`.
    FullSubSync { target_group_id: String },
}

impl VpnSharePolicy {
    /// Whether this policy exposes subscription secrets/URLs to peers in the circle.
    pub const fn exposes_subscription_secrets(&self) -> bool {
        matches!(self, Self::FullSubSync { .. })
    }

    /// Target outbound group ID if VPN sharing is enabled.
    pub fn target_group_id(&self) -> Option<&str> {
        match self {
            Self::Disabled => None,
            Self::ExitOnly { target_group_id } | Self::FullSubSync { target_group_id } => {
                Some(target_group_id.as_str())
            }
        }
    }

    /// Machine-stable mode string.
    pub const fn mode_str(&self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::ExitOnly { .. } => "exit_only",
            Self::FullSubSync { .. } => "full_sub_sync",
        }
    }
}

/// Explicit directional 5-tuple cross-circle bridge approved by the human owner.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BridgeRule {
    pub src_circle: String,
    pub src_peer: String,
    pub dst_circle: String,
    pub dst_peer: String,
    pub dst_port: u16,
}

/// Peer membership record scoped strictly inside one circle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CirclePeer {
    pub peer_id: String,
    pub device_slug: String,
    pub fqdn: String,
    pub virtual_ip: Ipv4Addr,
    pub online: bool,
}

/// Read-only redacted snapshot of a circle (Serialize-only, never exposes raw `root_key`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CircleView {
    pub circle_id: String,
    pub display_name: String,
    pub owner_actor: String,
    pub enabled: bool,
    pub root_key_id: String,
    pub pair_code_id: String,
    pub subnet_slot: u8,
    pub subnet_cidr: String,
    pub gateway_ip: Ipv4Addr,
    pub dns_suffix: String,
    pub isolation_policy: IsolationPolicy,
    pub vpn_share_policy: VpnSharePolicy,
    pub peer_count: usize,
    pub peers: Vec<CirclePeer>,
}

/// Machine-stable denial reason for cross-circle packet or DNS evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossCircleDenyReason {
    UnknownCircle,
    CircleDisabled,
    TargetCircleDisabled,
    UnknownPeer,
    HardIsolated,
    CrossCircleDnsDenied,
    InvalidDnsName,
    UnallocatedCgnatTarget,
}

/// Result of evaluating a packet or DNS query against circle hard-isolation policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum CrossCircleVerdict {
    AllowSameCircle {
        circle_id: String,
        resolved_ip: Option<Ipv4Addr>,
    },
    AllowByBridge {
        src_circle: String,
        dst_circle: String,
        dst_peer: String,
        dst_port: Option<u16>,
        resolved_ip: Option<Ipv4Addr>,
    },
    AllowExternalEgress {
        circle_id: String,
    },
    Deny {
        reason: CrossCircleDenyReason,
        src_circle: String,
        dst_circle: Option<String>,
    },
}

impl CrossCircleVerdict {
    pub const fn is_allowed(&self) -> bool {
        !matches!(self, Self::Deny { .. })
    }
}

/// Result of evaluating whether a circle peer may borrow VPN egress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum VpnShareVerdict {
    Allowed {
        circle_id: String,
        target_group_id: String,
        mode: &'static str,
        exposes_subscription_secrets: bool,
    },
    Denied {
        circle_id: String,
        reason: &'static str,
        exposes_subscription_secrets: bool,
    },
}

impl VpnShareVerdict {
    pub const fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

/// Per-circle exit node candidate record scoped strictly to one `circle_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CircleExitCandidate {
    pub circle_id: String,
    pub peer_id: String,
    pub share_policy: VpnSharePolicy,
    pub priority: u16,
    pub rtt_ms: u32,
    pub healthy: bool,
    pub revoked: bool,
}

/// Machine-stable fail-closed denial reason when no exit node can be assigned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitDenyReason {
    UnknownCircle,
    CircleDisabled,
    VpnShareDisabled,
    RequesterNotAuthorized,
    NoHealthyExitInCircle,
}

/// Machine-stable reason why an active exit node failed over to a standby peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitFailoverReason {
    PeerOfflineOrRemoved,
    ExitRevoked,
    ExitUnhealthy,
    PolicyIncompatible,
}

/// Immutable audit record emitted whenever a circle seamlessly switches exit nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExitFailoverEvent {
    pub circle_id: String,
    pub from_peer_id: String,
    pub to_peer_id: String,
    pub reason: ExitFailoverReason,
}

/// Outcome of resolving or failing over an exit node for `(circle_id, requester_peer_id)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum CircleExitVerdict {
    Selected {
        circle_id: String,
        exit_peer_id: String,
        exit_virtual_ip: Ipv4Addr,
        target_group_id: String,
        mode: &'static str,
        exposes_subscription_secrets: bool,
        failover_occurred: bool,
        previous_exit_peer_id: Option<String>,
    },
    NoAvailableExit {
        circle_id: String,
        reason: ExitDenyReason,
        cleared_previous_exit: Option<String>,
    },
}

impl CircleExitVerdict {
    pub const fn is_selected(&self) -> bool {
        matches!(self, Self::Selected { .. })
    }

    pub fn exit_peer_id(&self) -> Option<&str> {
        match self {
            Self::Selected { exit_peer_id, .. } => Some(exit_peer_id.as_str()),
            Self::NoAvailableExit { .. } => None,
        }
    }
}
