//! Double Symmetric NAT guaranteed-reachability traversal engine (`flx-mesh`):
//! - Multi-STUN RFC 5389/5780 probing & NAT mapping/stride classification
//!   (`EndpointIndependent` Cone vs `AddressPortDependent` Symmetric)
//! - RFC 6887 PCP / RFC 6886 NAT-PMP typed codecs, bounded-timeout probe & lease manager
//! - AEAD ChaCha20-Poly1305 circle-isolated UDP wire protocol (`FLXN`)
//! - Bounded anti-diagonal sequential port-window predictor
//! - 0s encrypted relay first-connect -> seamless `< 15ms` direct P2P upgrade ->
//!   hard-isolated same-circle Exit Node borrow fallback

mod lease;
mod mapping;
mod nat_types;
mod peer;
mod predictor;
mod session;
mod session_driver;
mod session_packet;
mod session_types;
mod stun_probe;
mod transport;
mod wire;

pub use lease::{
    MAX_PORT_MAPPING_LEASE_SECS, MAX_PORT_MAPPING_PROBE_TIMEOUT, MIN_PORT_MAPPING_LEASE_SECS,
    PortMappingLease, PortMappingLeaseManager, PortMappingProbeOutcome,
};
pub use mapping::{
    NatPmpMapResponse, NatPmpResultCode, PcpMapResponse, PcpResultCode,
    decode_nat_pmp_udp_response_detailed, decode_pcp_map_response_detailed,
    encode_nat_pmp_udp_response, encode_pcp_map_response,
};
pub use nat_types::{
    ConcurrentStunReport, DetailedNatType, NatMappingBehavior, NatStridePattern, StunObservation,
    classify_detailed_nat, infer_port_stride,
};
pub use peer::DoubleSymmetricPeer;
pub use predictor::{
    MAX_PREDICTED_PORTS_PER_ROUND, MAX_PREDICTED_PUNCH_ROUNDS, MAX_TOTAL_PUNCH_PROBES,
    PeerPunchTarget, PortPredictionBudget, PunchRole, SymmetricPortPredictor,
    compute_predicted_port_window,
};
pub use session::DoubleSymmetricSession;
pub use session_types::{
    CircleBorrowFallback, DeliveredTraversalFrame, DoubleSymmetricConfig,
    DoubleSymmetricPeerTelemetry, DoubleSymmetricTelemetry, TraversalSendReceipt,
    TraversalTransportPath,
};
pub use stun_probe::{
    STUN_ATTR_CHANGE_REQUEST, decode_stun_change_request, encode_stun_change_request,
    probe_stun_concurrent, probe_stun_ordered_socket, probe_stun_with_filtering,
};
pub use transport::{
    MAX_TRAVERSAL_DATAGRAM_BYTES, NAT_GATEWAY_ENVELOPE_LEN, NAT_GATEWAY_ENVELOPE_MAGIC,
    TraversalSocket, decode_gateway_frame, encode_gateway_frame,
};
pub use wire::{
    MAX_TRAVERSAL_PAYLOAD_BYTES, NAT_TRAVERSAL_AEAD_TAG_LEN, NAT_TRAVERSAL_HEADER_LEN,
    NAT_TRAVERSAL_MAGIC, NAT_TRAVERSAL_VERSION, NatTraversalError, NatTraversalFrame,
    NatTraversalFrameKind, TraversalRelayHeader, derive_traversal_circle_tag,
    peek_traversal_relay_header,
};
