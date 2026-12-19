//! Core constants, 4-lane QoS descriptors, redacted opaque byte-frame payload wrapper,
//! and lane depth telemetry for the Wave 65 `sovereign.stream.v1` L1 real-time stream pipe.
//!
//! `flx` treats every frame payload as opaque bytes (`<= 256 KiB` decoded) and NEVER decrypts,
//! parses, or logs payload contents in `Debug`, diagnostics, or audit records.

use std::fmt;

use flx_core::{GuardrailError, QosClass};
use flx_mesh::{FourLanePolicy, QosLane};
use serde::Serialize;

use crate::sync_pipe::{decode_strict_base64, encode_standard_base64};
use crate::tunnel::guard::contains_control_or_invisible;

/// Authoritative transport schema identifier for the Wave 65 4-lane stream pipe.
pub const SCHEMA_SOVEREIGN_STREAM_V1: &str = "sovereign.stream.v1";
/// Maximum concurrent open streams tracked by `StreamPipeManager` (anti-OOM cap).
pub const MAX_ACTIVE_STREAMS: usize = 32;
/// Bounded closed/revoked/expired stream history ring capacity.
pub const MAX_HISTORY_STREAMS: usize = 64;
/// Bounded per-lane queue depth per stream (`realtime_av`/`spatial_sensor` drop oldest;
/// `signaling`/`control_tunnel` return explicit `CONFLICT` backpressure).
pub const MAX_FRAMES_PER_LANE: usize = 128;
/// Hard decoded payload byte cap per frame (256 KiB).
pub const MAX_STREAM_PAYLOAD_BYTES: usize = 256 * 1024;
/// Canonical standard RFC 4648 base64 length cap for `MAX_STREAM_PAYLOAD_BYTES`.
pub const MAX_STREAM_B64_LEN: usize = MAX_STREAM_PAYLOAD_BYTES.div_ceil(3) * 4;
/// Default stream TTL in seconds (1 hour).
pub const DEFAULT_STREAM_TTL_SECS: u64 = 3_600;
/// Hard upper bound on stream TTL in seconds (24 hours; anti-permanent-pinning).
pub const MAX_STREAM_TTL_SECS: u64 = 86_400;
/// Default per-frame `max_age_ms` for bounded drop-oldest real-time lanes.
pub const DEFAULT_REALTIME_MAX_AGE_MS: u64 = 500;
/// Default per-frame `max_age_ms` for reliable control lanes.
pub const DEFAULT_CONTROL_MAX_AGE_MS: u64 = 5_000;
/// Hard upper bound on per-frame `max_age_ms` (60 seconds; anti-permanent-pinning).
pub const MAX_FRAME_MAX_AGE_MS: u64 = 60_000;
/// Default page size for `stream.recv`.
pub const DEFAULT_STREAM_RECV_LIMIT: usize = 16;
/// Maximum page size for `stream.recv`.
pub const MAX_STREAM_RECV_LIMIT: usize = 64;
/// Default bounded stream summary list size for `stream.status`.
pub const DEFAULT_STREAM_STATUS_LIMIT: usize = 32;
/// Maximum bounded stream summary list size for `stream.status`.
pub const MAX_STREAM_STATUS_LIMIT: usize = 64;
/// Maximum consecutive high-priority (`signaling`/`control_tunnel`) pops before granting an
/// anti-starvation WFQ slot to a waiting real-time lane.
pub const WFQ_HIGH_BURST_LIMIT: u32 = 4;

/// Fixed 4-lane real-time QoS classes reusing `flx_mesh::QosLane` & `flx_core::QosClass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamLane {
    Signaling = 0,
    ControlTunnel = 1,
    SpatialSensor = 2,
    RealtimeAv = 3,
}

impl StreamLane {
    pub const ALL: [Self; 4] = [
        Self::Signaling,
        Self::ControlTunnel,
        Self::SpatialSensor,
        Self::RealtimeAv,
    ];

    pub const NAMES: [&'static str; 4] = [
        "signaling",
        "control_tunnel",
        "spatial_sensor",
        "realtime_av",
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn wire_id(self) -> u8 {
        self as u8
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Signaling => "signaling",
            Self::ControlTunnel => "control_tunnel",
            Self::SpatialSensor => "spatial_sensor",
            Self::RealtimeAv => "realtime_av",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "signaling" => Some(Self::Signaling),
            "control_tunnel" | "interactive" | "Interactive" => Some(Self::ControlTunnel),
            "spatial_sensor" => Some(Self::SpatialSensor),
            "realtime_av" => Some(Self::RealtimeAv),
            _ => None,
        }
    }

    pub const fn to_qos_lane(self) -> QosLane {
        match self {
            Self::Signaling => QosLane::Signaling,
            Self::ControlTunnel => QosLane::ControlTunnel,
            Self::SpatialSensor => QosLane::SpatialSensor,
            Self::RealtimeAv => QosLane::RealtimeAv,
        }
    }

    pub const fn to_qos_class(self) -> QosClass {
        match self {
            Self::Signaling => QosClass::Signaling,
            Self::ControlTunnel => QosClass::ControlTunnel,
            Self::SpatialSensor => QosClass::SpatialSensor,
            Self::RealtimeAv => QosClass::RealtimeAv,
        }
    }

    /// Reuse the canonical `FourLanePolicy` lane weight from `flx-mesh`.
    pub fn wfq_weight(self) -> u32 {
        FourLanePolicy::default().lane_weights[self.to_qos_lane().index()].max(1)
    }

    /// `true` for drop-oldest bounded real-time lanes (`realtime_av`, `spatial_sensor`);
    /// `false` for reliable control lanes (`signaling`, `control_tunnel`) which apply backpressure.
    pub const fn is_drop_oldest(self) -> bool {
        self.to_qos_lane().is_realtime_bounded()
    }

    /// Default per-frame freshness budget (`500 ms` real-time, `5000 ms` control).
    pub const fn default_max_age_ms(self) -> u64 {
        if self.is_drop_oldest() {
            DEFAULT_REALTIME_MAX_AGE_MS
        } else {
            DEFAULT_CONTROL_MAX_AGE_MS
        }
    }
}

/// Frame direction on a `sovereign.stream.v1` session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamDirection {
    Outbound,
    Inbound,
}

impl StreamDirection {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "outbound" => Some(Self::Outbound),
            "inbound" => Some(Self::Inbound),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Outbound => "outbound",
            Self::Inbound => "inbound",
        }
    }
}

/// Lifecycle state of a `sovereign.stream.v1` session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamState {
    Open,
    Closed,
    Expired,
    Revoked,
}

impl StreamState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
        }
    }
}

/// Redacted opaque RFC 4648 base64 payload bounded to `1..=256 KiB` decoded bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct OpaqueStreamPayload {
    b64: String,
    decoded_len: usize,
}

impl OpaqueStreamPayload {
    pub fn new_verified(raw: &str) -> Result<Self, GuardrailError> {
        if contains_control_or_invisible(raw) {
            return Err(GuardrailError::invalid_argument(
                "payload_b64",
                "payload_b64 contains forbidden control or invisible characters",
            ));
        }
        let trimmed = raw.trim();
        if trimmed.len() > MAX_STREAM_B64_LEN {
            return Err(GuardrailError::invalid_argument(
                "payload_b64",
                &format!("payload_b64 exceeds {MAX_STREAM_PAYLOAD_BYTES} byte decoded limit"),
            ));
        }
        let decoded = decode_strict_base64(trimmed).map_err(|_| {
            GuardrailError::invalid_argument(
                "payload_b64",
                &format!("invalid base64 or exceeds {MAX_STREAM_PAYLOAD_BYTES} bytes"),
            )
        })?;
        if decoded.is_empty() || decoded.len() > MAX_STREAM_PAYLOAD_BYTES {
            return Err(GuardrailError::invalid_argument(
                "payload_b64",
                &format!("decoded payload must be 1..={MAX_STREAM_PAYLOAD_BYTES} bytes"),
            ));
        }
        Ok(Self {
            b64: trimmed.to_string(),
            decoded_len: decoded.len(),
        })
    }

    pub fn from_raw_bytes(bytes: &[u8]) -> Result<Self, GuardrailError> {
        if bytes.is_empty() || bytes.len() > MAX_STREAM_PAYLOAD_BYTES {
            return Err(GuardrailError::invalid_argument(
                "payload_b64",
                &format!("raw payload must be 1..={MAX_STREAM_PAYLOAD_BYTES} bytes"),
            ));
        }
        Ok(Self {
            b64: encode_standard_base64(bytes),
            decoded_len: bytes.len(),
        })
    }

    pub fn as_b64_str(&self) -> &str {
        &self.b64
    }

    pub const fn decoded_len(&self) -> usize {
        self.decoded_len
    }
}

impl fmt::Debug for OpaqueStreamPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OpaqueStreamPayload([REDACTED; {}B])", self.decoded_len)
    }
}

impl Serialize for OpaqueStreamPayload {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.b64)
    }
}

/// Per-lane current queue depths.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct LaneDepths {
    pub signaling: usize,
    pub control_tunnel: usize,
    pub spatial_sensor: usize,
    pub realtime_av: usize,
}

impl LaneDepths {
    pub const fn from_counts(counts: [usize; 4]) -> Self {
        Self {
            signaling: counts[StreamLane::Signaling.index()],
            control_tunnel: counts[StreamLane::ControlTunnel.index()],
            spatial_sensor: counts[StreamLane::SpatialSensor.index()],
            realtime_av: counts[StreamLane::RealtimeAv.index()],
        }
    }

    pub const fn total(&self) -> usize {
        self.signaling + self.control_tunnel + self.spatial_sensor + self.realtime_av
    }

    pub fn add_assign(&mut self, other: &Self) {
        self.signaling = self.signaling.saturating_add(other.signaling);
        self.control_tunnel = self.control_tunnel.saturating_add(other.control_tunnel);
        self.spatial_sensor = self.spatial_sensor.saturating_add(other.spatial_sensor);
        self.realtime_av = self.realtime_av.saturating_add(other.realtime_av);
    }
}
