//! Zero-config `< 300ms` weak-network roaming keepalive and authenticated NAT rebind engine.
//!
//! Provides:
//! - Circle-keyed BLAKE3 authenticated 3-way migration handshakes (`MigrateInit` ->
//!   `MigrateChallenge` -> `MigrateConfirm` -> `MigrateAck`) with strictly monotonic
//!   `migration_epoch` to prevent off-path source spoofing and replay hijacking.
//! - Zero-drop, zero-reorder reliable control buffering across Wi-Fi <-> 5G local UDP socket
//!   rebinds, direct-path blackholes, millisecond relay fallback, and concurrent NAT hole-punch
//!   automatic direct upgrade.
//! - Strict fail-closed circle isolation with zero wire information leakage.

mod driver;
mod driver_rx;
mod driver_tick;
mod dtn_queue;
mod multipath_dtn;
mod multipath_dtn_driver;
mod multipath_dtn_peer;
mod peer;
mod session;
mod types;
mod wire;

pub use dtn_queue::{
    DEFAULT_DTN_MAX_BYTES, DEFAULT_DTN_MAX_FRAMES, DtnEnqueueOutcome, DtnOutageQueue, DtnPriority,
    DtnQueueConfig, DtnQueueStats, DtnQueuedFrame,
};
pub use multipath_dtn::{
    CandidatePathKind, CandidatePathSpec, MultipathDeliveredFrame, MultipathDtnConfig,
    MultipathDtnTelemetry, PathHealthSnapshot,
};
pub use multipath_dtn_driver::MultipathDtnSession;
pub use multipath_dtn_peer::MultipathDtnPeer;
pub use peer::RoamUdpPeer;
pub use session::{RoamKeepaliveSession, bind_ephemeral_loopback_udp};
pub use types::{
    RoamControlReceipt, RoamError, RoamKeepaliveConfig, RoamKeepaliveTelemetry, RoamPathSlot,
    RoamPeerTelemetry,
};
pub use wire::{
    MAX_ROAM_PAYLOAD_BYTES, ROAM_WIRE_HEADER_LEN, ROAM_WIRE_MAC_LEN, ROAM_WIRE_MAGIC,
    ROAM_WIRE_VERSION, RoamFrameKind, RoamWireFrame, derive_roam_circle_tag,
};
