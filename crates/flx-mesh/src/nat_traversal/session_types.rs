//! Shared configuration, telemetry, control receipts, and same-circle Exit Node borrow
//! fallback types for the double-symmetric NAT traversal engine.

use flx_core::VecMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::circle::{CircleExitFailover, CircleExitVerdict, CircleManager, ExitDenyReason};

use super::predictor::{PeerPunchTarget, PortPredictionBudget};

/// Active transport path selected by `DoubleSymmetricSession`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraversalTransportPath {
    EncryptedRelay,
    DirectP2p,
    CircleExitBorrow {
        circle_id: String,
        exit_peer_id: String,
        exit_virtual_ip: Ipv4Addr,
    },
}

/// Optional same-circle Exit Node borrowing fallback invoked strictly when direct
/// double-symmetric UDP hole punching is completely blocked by carrier NAT/firewalls.
#[derive(Debug, Clone)]
pub struct CircleBorrowFallback {
    pub circles: CircleManager,
    pub failover: CircleExitFailover,
    pub requester_peer_id: String,
    pub exit_udp_endpoints: VecMap<String, SocketAddr>,
}

impl CircleBorrowFallback {
    pub fn new(
        circles: CircleManager,
        failover: CircleExitFailover,
        requester_peer_id: impl Into<String>,
    ) -> Self {
        Self {
            circles,
            failover,
            requester_peer_id: requester_peer_id.into(),
            exit_udp_endpoints: VecMap::new(),
        }
    }

    pub fn with_exit_endpoint(mut self, exit_peer_id: impl Into<String>, addr: SocketAddr) -> Self {
        self.exit_udp_endpoints.insert(exit_peer_id.into(), addr);
        self
    }

    /// Resolve a healthy, authorized Exit Node strictly inside `expected_circle_id`.
    /// Cross-circle exits are structurally unreachable and denied fail-closed.
    pub fn resolve_same_circle_exit(
        &mut self,
        expected_circle_id: &str,
    ) -> Result<(TraversalTransportPath, Option<SocketAddr>), ExitDenyReason> {
        match self.failover.resolve_or_failover(
            &self.circles,
            expected_circle_id,
            &self.requester_peer_id,
        ) {
            CircleExitVerdict::Selected {
                circle_id,
                exit_peer_id,
                exit_virtual_ip,
                ..
            } if circle_id == expected_circle_id => {
                let endpoint = self.exit_udp_endpoints.get(&exit_peer_id).copied();
                Ok((
                    TraversalTransportPath::CircleExitBorrow {
                        circle_id,
                        exit_peer_id,
                        exit_virtual_ip,
                    },
                    endpoint,
                ))
            }
            CircleExitVerdict::Selected { .. } => Err(ExitDenyReason::RequesterNotAuthorized),
            CircleExitVerdict::NoAvailableExit { reason, .. } => Err(reason),
        }
    }
}

/// Configuration for `DoubleSymmetricSession` and `DoubleSymmetricPeer`.
#[derive(Debug, Clone)]
pub struct DoubleSymmetricConfig {
    pub circle_id: String,
    pub session_id: [u8; 16],
    pub local_tag: [u8; 8],
    pub remote_tag: [u8; 8],
    pub relay_addr: SocketAddr,
    pub remote_punch_target: Option<PeerPunchTarget>,
    pub punch_budget: PortPredictionBudget,
    /// Optional delay before starting background punching so 0s relay first-connect is observable.
    pub punch_start_delay: Duration,
    /// Periodic direct RTT probe interval after P2P promotion.
    pub direct_probe_interval: Duration,
    /// Consecutive direct probe failures before falling back to relay / circle borrow.
    pub direct_fail_threshold: u32,
    /// Timeout for a single direct probe reply.
    pub direct_probe_timeout: Duration,
    /// Retransmission interval for unacked control frames (guarantees 0 loss across path switches).
    pub control_retransmit_interval: Duration,
    /// Maximum end-to-end wait for `send_control` to receive peer ACK.
    pub max_send_wait: Duration,
    /// Optional same-circle Exit Node fallback when direct punching is blocked.
    pub circle_borrow: Option<CircleBorrowFallback>,
}

impl DoubleSymmetricConfig {
    pub fn new(
        circle_id: impl Into<String>,
        session_id: [u8; 16],
        local_tag: [u8; 8],
        remote_tag: [u8; 8],
        relay_addr: SocketAddr,
    ) -> Self {
        Self {
            circle_id: circle_id.into(),
            session_id,
            local_tag,
            remote_tag,
            relay_addr,
            remote_punch_target: None,
            punch_budget: PortPredictionBudget::default(),
            punch_start_delay: Duration::from_millis(5),
            direct_probe_interval: Duration::from_millis(12),
            direct_fail_threshold: 3,
            direct_probe_timeout: Duration::from_millis(40),
            control_retransmit_interval: Duration::from_millis(15),
            max_send_wait: Duration::from_secs(3),
            circle_borrow: None,
        }
    }
}

/// Receipt returned when a control frame is durably ACKed by the remote peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraversalSendReceipt {
    pub seq: u64,
    pub path: TraversalTransportPath,
    pub rtt_us: u64,
}

/// Strictly ordered control frame delivered by `DoubleSymmetricPeer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveredTraversalFrame {
    pub seq: u64,
    pub payload: Vec<u8>,
    pub via_direct: bool,
}

/// Live telemetry snapshot for `DoubleSymmetricSession`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoubleSymmetricTelemetry {
    pub active_path: TraversalTransportPath,
    pub direct_peer_addr: Option<SocketAddr>,
    pub promotions: u64,
    pub fallbacks: u64,
    pub punch_probes_sent: usize,
    pub punch_exhausted: bool,
    pub relay_frames_sent: u64,
    pub direct_frames_sent: u64,
    pub borrow_frames_sent: u64,
    pub control_retransmits: u64,
    pub acked_control_frames: u64,
    pub pending_control_frames: usize,
    pub direct_p50_rtt_us: u64,
    pub direct_p99_rtt_us: u64,
    pub direct_samples: usize,
    pub cross_circle_rejected: u64,
    pub forged_packets_rejected: u64,
    pub circle_borrow_denied: Option<ExitDenyReason>,
}

/// Live telemetry snapshot for `DoubleSymmetricPeer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoubleSymmetricPeerTelemetry {
    pub direct_peer_addr: Option<SocketAddr>,
    pub punch_probes_sent: usize,
    pub punch_exhausted: bool,
    pub delivered_frames: usize,
    pub direct_control_received: u64,
    pub relay_control_received: u64,
    pub cross_circle_rejected: u64,
    pub forged_packets_rejected: u64,
}

/// Compute nearest-rank percentile (`p` in `0..=100`) on a pre-sorted microsecond slice.
pub fn percentile_u64(sorted: &[u64], p: u64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() as u64).saturating_mul(p).div_ceil(100)).saturating_sub(1) as usize;
    sorted[idx.min(sorted.len() - 1)]
}
