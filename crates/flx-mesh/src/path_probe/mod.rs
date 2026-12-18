//! Real async UDP loopback/LAN path prober and hysteresis-stabilized seamless path-switching
//! engine (`LanDirect` `<15ms` / `P2pPunch` / `RelayFallback`).

mod control_wire;
mod switcher;
mod types;
mod udp;
mod upgrade;
mod wire;

pub use control_wire::{
    CONTROL_WIRE_HEADER_LEN, CONTROL_WIRE_MAGIC, ControlWireFrame, ControlWireKind,
    DeliveredControlFrame, FaultableDirectUdpProxy, MAX_CONTROL_PAYLOAD_BYTES, UdpControlPeer,
};
pub use switcher::PathSwitchEngine;
pub use types::{
    ControlFrame, ControlSendReceipt, DirectUpgradeConfig, DirectUpgradeTelemetry,
    LAN_DIRECT_MAX_LOSS_BPS, LAN_DIRECT_MAX_RTT_US, PathProbeObservation, PathSwitchConfig,
    PathSwitchDecision, PathSwitchTelemetry, PathTier,
};
pub use udp::{UdpPathProber, UdpProbeResponder, UdpProbeSample, UdpProbeStats};
pub use upgrade::RelayDirectUpgradeSession;
pub use wire::{
    PathProbeError, UDP_PROBE_MAGIC, UDP_PROBE_PACKET_LEN, UdpProbeKind, UdpProbePacket,
};
