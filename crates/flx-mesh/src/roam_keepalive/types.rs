//! Configuration, error, and Serialize-only telemetry contracts for `roam_keepalive`.

use std::net::SocketAddr;
use std::time::Duration;

use serde::Serialize;
use thiserror::Error;

use crate::path_probe::{PathSwitchConfig, PathTier};

/// Authenticated transport slot bound to a verified peer `SocketAddr` and monotonic epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum RoamPathSlot {
    Relay = 0,
    Direct = 1,
}

impl RoamPathSlot {
    pub const fn index(self) -> usize {
        match self {
            Self::Relay => 0,
            Self::Direct => 1,
        }
    }

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Relay),
            1 => Some(Self::Direct),
            _ => None,
        }
    }
}

/// Errors returned by the zero-config roam keepalive & NAT rebind engine.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RoamError {
    #[error("malformed roam frame: {0}")]
    MalformedFrame(&'static str),
    #[error("roam frame failed circle-keyed MAC verification")]
    InvalidAuth,
    #[error("roam frame rejected due to cross-circle isolation")]
    CrossCircleRejected,
    #[error("stale migration epoch {received} (current {current})")]
    StaleMigrationEpoch { received: u64, current: u64 },
    #[error("roam operation timed out")]
    Timeout,
    #[error("CSPRNG failure generating roam nonce")]
    RngFailure,
    #[error("reliable control frame queue full (cap {cap})")]
    ControlQueueFull { cap: usize },
    #[error("UDP socket I/O error: {0}")]
    Io(String),
    #[error("roam keepalive session closed")]
    SessionClosed,
}

/// Tuning parameters for [`super::RoamKeepaliveSession`] (`< 300ms` handoff budget).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoamKeepaliveConfig {
    pub switch: PathSwitchConfig,
    pub direct_tier: PathTier,
    pub probe_interval: Duration,
    pub probe_timeout: Duration,
    pub migrate_retransmit_interval: Duration,
    pub control_retransmit_interval: Duration,
    pub max_send_wait: Duration,
    pub rebind_timeout: Duration,
}

impl Default for RoamKeepaliveConfig {
    fn default() -> Self {
        Self {
            switch: PathSwitchConfig::default(),
            direct_tier: PathTier::LanDirect,
            probe_interval: Duration::from_millis(10),
            probe_timeout: Duration::from_millis(25),
            migrate_retransmit_interval: Duration::from_millis(12),
            control_retransmit_interval: Duration::from_millis(15),
            max_send_wait: Duration::from_secs(2),
            rebind_timeout: Duration::from_millis(280),
        }
    }
}

/// End-to-end delivery receipt for a reliable control frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RoamControlReceipt {
    pub seq: u64,
    pub acked_on_path: PathTier,
    pub migration_epoch: u64,
}

/// Read-only structured telemetry for [`super::RoamKeepaliveSession`] (Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RoamKeepaliveTelemetry {
    pub active_path: PathTier,
    pub migration_epoch: u64,
    pub roam_count: u64,
    pub last_handoff_ms: Option<u64>,
    pub max_handoff_ms: u64,
    pub last_direct_upgrade_ms: Option<u64>,
    pub control_frames_sent: u64,
    pub control_frames_acked: u64,
    pub control_frames_lost: u64,
    pub control_retransmits: u64,
    pub pending_control_frames: usize,
    pub direct_upgrades: u64,
    pub relay_fallbacks: u64,
    pub rejected_spoofed_migrations: u64,
    pub rejected_cross_circle: u64,
    pub direct_p50_rtt_us: u64,
    pub direct_p99_rtt_us: u64,
    pub relay_frames_sent: u64,
    pub direct_frames_sent: u64,
    pub local_addr: SocketAddr,
}

/// Read-only structured telemetry for [`super::RoamUdpPeer`] (Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RoamPeerTelemetry {
    pub migration_epoch: u64,
    pub relay_epoch: u64,
    pub direct_epoch: u64,
    pub authorized_relay_addr: Option<SocketAddr>,
    pub authorized_direct_addr: Option<SocketAddr>,
    pub migrations_accepted: u64,
    pub rejected_spoofed_migrations: u64,
    pub rejected_cross_circle: u64,
    pub probes_answered: u64,
    pub control_frames_delivered: u64,
    pub control_duplicates_ignored: u64,
    pub control_acks_sent: u64,
}
