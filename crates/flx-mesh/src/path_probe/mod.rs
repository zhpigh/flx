//! Real async UDP loopback/LAN path prober and hysteresis-stabilized seamless path-switching
//! engine (`LanDirect` `<15ms` / `P2pPunch` / `RelayFallback`).

mod switcher;
mod types;
mod udp;
mod wire;

pub use switcher::PathSwitchEngine;
pub use types::{
    ControlFrame, LAN_DIRECT_MAX_LOSS_BPS, LAN_DIRECT_MAX_RTT_US, PathProbeObservation,
    PathSwitchConfig, PathSwitchDecision, PathSwitchTelemetry, PathTier,
};
pub use udp::{UdpPathProber, UdpProbeResponder, UdpProbeSample, UdpProbeStats};
pub use wire::{
    PathProbeError, UDP_PROBE_MAGIC, UDP_PROBE_PACKET_LEN, UdpProbeKind, UdpProbePacket,
};
