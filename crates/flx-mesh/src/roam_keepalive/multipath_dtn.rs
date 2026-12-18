//! Multi-path candidate types, EWMA path health scorer, and authenticated wire framing
//! for `mgo`/`ori` zero-drop multi-path probing + bounded DTN outage recovery.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::circle::CircleRootKey;

use super::dtn_queue::{DtnPriority, DtnQueueConfig, DtnQueueStats};
use super::types::RoamError;
use super::wire::{MAX_ROAM_PAYLOAD_BYTES, derive_roam_circle_tag};

pub(super) const DTN_WIRE_MAGIC: [u8; 4] = *b"FLXD";
pub(super) const DTN_WIRE_VERSION: u8 = 1;
pub(super) const DTN_WIRE_HEADER_LEN: usize = 42;
pub(super) const DTN_WIRE_MAC_LEN: usize = 32;
const DTN_WIRE_MAC_DOMAIN: &[u8] = b"flx-multipath-dtn-v1:";
const LOSS_WINDOW_BITS: u32 = 16;

/// Candidate transport path class probed concurrently by [`super::MultipathDtnSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidatePathKind {
    WifiDirect,
    CellularDirect,
    RelayBackup,
}

impl CandidatePathKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WifiDirect => "wifi_direct",
            Self::CellularDirect => "cellular_direct",
            Self::RelayBackup => "relay_backup",
        }
    }

    pub const fn preference_penalty_us(self) -> u64 {
        match self {
            Self::WifiDirect => 0,
            Self::CellularDirect => 3_000,
            Self::RelayBackup => 10_000,
        }
    }
}

/// Registration entry for one concurrently probed candidate UDP path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CandidatePathSpec {
    pub id: u8,
    pub kind: CandidatePathKind,
    pub addr: SocketAddr,
}

/// Live EWMA latency, loss, and health snapshot for one candidate path (Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PathHealthSnapshot {
    pub id: u8,
    pub kind: CandidatePathKind,
    pub addr: SocketAddr,
    pub reachable: bool,
    pub ewma_rtt_us: u64,
    pub loss_bps: u16,
    pub consecutive_timeouts: u32,
    pub score: u64,
    pub probes_sent: u64,
    pub probes_acked: u64,
}

/// Tuning parameters for concurrent multi-path probing and bounded DTN outage buffering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MultipathDtnConfig {
    pub probe_interval: Duration,
    pub probe_timeout: Duration,
    pub retransmit_interval: Duration,
    pub outage_timeout_threshold: u32,
    pub switch_hysteresis_us: u64,
    pub dtn: DtnQueueConfig,
}

impl Default for MultipathDtnConfig {
    fn default() -> Self {
        Self {
            probe_interval: Duration::from_millis(20),
            probe_timeout: Duration::from_millis(45),
            retransmit_interval: Duration::from_millis(20),
            outage_timeout_threshold: 2,
            switch_hysteresis_us: 3_000,
            dtn: DtnQueueConfig::default(),
        }
    }
}

/// Read-only structured telemetry for [`super::MultipathDtnSession`] (Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MultipathDtnTelemetry {
    pub active_path_id: Option<u8>,
    pub active_path_kind: Option<CandidatePathKind>,
    pub all_paths_down: bool,
    pub path_switches: u64,
    pub outage_events: u64,
    pub recoveries: u64,
    pub frames_sent: u64,
    pub frames_acked: u64,
    pub dtn_buffered_during_outage: u64,
    pub dtn_replayed_on_recovery: u64,
    pub dtn_stats: DtnQueueStats,
    pub paths: Vec<PathHealthSnapshot>,
}

/// One authenticated frame delivered to [`super::MultipathDtnPeer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultipathDeliveredFrame {
    pub seq: u64,
    pub priority: DtnPriority,
    pub received_on_path_id: u8,
    pub payload: Vec<u8>,
}

#[derive(Debug)]
pub(super) struct PathSlot {
    pub spec: CandidatePathSpec,
    pub reachable: bool,
    pub ewma_rtt_us: u64,
    pub has_rtt: bool,
    outcome_window: u16,
    outcome_count: u32,
    pub consecutive_timeouts: u32,
    pub probes_sent: u64,
    pub probes_acked: u64,
    pub pending_probe: Option<(u64, Instant)>,
}

impl PathSlot {
    pub(super) fn new(spec: CandidatePathSpec) -> Self {
        Self {
            spec,
            reachable: false,
            ewma_rtt_us: 0,
            has_rtt: false,
            outcome_window: 0,
            outcome_count: 0,
            consecutive_timeouts: 0,
            probes_sent: 0,
            probes_acked: 0,
            pending_probe: None,
        }
    }

    fn record_outcome(&mut self, success: bool) {
        self.outcome_window = (self.outcome_window << 1) | u16::from(success);
        self.outcome_count = (self.outcome_count + 1).min(LOSS_WINDOW_BITS);
    }

    pub(super) fn loss_bps(&self) -> u16 {
        if self.outcome_count == 0 {
            return 0;
        }
        let mask = if self.outcome_count >= LOSS_WINDOW_BITS {
            u16::MAX
        } else {
            (1u16 << self.outcome_count) - 1
        };
        let ok = (self.outcome_window & mask).count_ones();
        let lost = self.outcome_count.saturating_sub(ok);
        ((lost as u64 * 10_000) / self.outcome_count as u64) as u16
    }

    pub(super) fn score(&self) -> u64 {
        if !self.reachable {
            return u64::MAX;
        }
        let rtt = if self.has_rtt {
            self.ewma_rtt_us
        } else {
            50_000
        };
        rtt.saturating_add((self.loss_bps() as u64).saturating_mul(50))
            .saturating_add(self.spec.kind.preference_penalty_us())
    }

    pub(super) fn on_pong(&mut self, probe_seq: u64, now: Instant) {
        let Some((pending_seq, sent_at)) = self.pending_probe else {
            return;
        };
        if pending_seq != probe_seq {
            return;
        }
        self.pending_probe = None;
        let sample_us = now.saturating_duration_since(sent_at).as_micros().max(1) as u64;
        self.ewma_rtt_us = if self.has_rtt {
            (self.ewma_rtt_us.saturating_mul(3).saturating_add(sample_us)) / 4
        } else {
            self.has_rtt = true;
            sample_us
        };
        self.probes_acked = self.probes_acked.saturating_add(1);
        self.consecutive_timeouts = 0;
        self.reachable = true;
        self.record_outcome(true);
    }

    pub(super) fn check_timeout(
        &mut self,
        now: Instant,
        probe_timeout: Duration,
        outage_thresh: u32,
    ) -> bool {
        if let Some((_, sent_at)) = self.pending_probe
            && now.saturating_duration_since(sent_at) >= probe_timeout
        {
            self.pending_probe = None;
            self.consecutive_timeouts = self.consecutive_timeouts.saturating_add(1);
            self.record_outcome(false);
            if self.consecutive_timeouts >= outage_thresh {
                self.reachable = false;
            }
            return true;
        }
        false
    }

    pub(super) fn snapshot(&self) -> PathHealthSnapshot {
        PathHealthSnapshot {
            id: self.spec.id,
            kind: self.spec.kind,
            addr: self.spec.addr,
            reachable: self.reachable,
            ewma_rtt_us: self.ewma_rtt_us,
            loss_bps: self.loss_bps(),
            consecutive_timeouts: self.consecutive_timeouts,
            score: self.score(),
            probes_sent: self.probes_sent,
            probes_acked: self.probes_acked,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum DtnWireKind {
    ProbePing = 1,
    ProbePong = 2,
    DtnData = 3,
    DtnAck = 4,
}

impl DtnWireKind {
    pub(super) const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::ProbePing),
            2 => Some(Self::ProbePong),
            3 => Some(Self::DtnData),
            4 => Some(Self::DtnAck),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DtnWireFrame {
    pub kind: DtnWireKind,
    pub path_id: u8,
    pub priority: DtnPriority,
    pub session_id: [u8; 16],
    pub seq: u64,
    pub payload: Vec<u8>,
}

impl DtnWireFrame {
    pub(super) fn encode_signed(
        &self,
        circle_key: &CircleRootKey,
        circle_id: &str,
    ) -> Result<Vec<u8>, RoamError> {
        if self.payload.len() > MAX_ROAM_PAYLOAD_BYTES {
            return Err(RoamError::MalformedFrame("dtn payload exceeds maximum"));
        }
        let len_u16 = u16::try_from(self.payload.len())
            .map_err(|_| RoamError::MalformedFrame("dtn payload exceeds u16"))?;
        let tag = derive_roam_circle_tag(circle_key, circle_id);
        let mut out =
            Vec::with_capacity(DTN_WIRE_HEADER_LEN + self.payload.len() + DTN_WIRE_MAC_LEN);
        out.extend_from_slice(&DTN_WIRE_MAGIC);
        out.push(DTN_WIRE_VERSION);
        out.push(self.kind as u8);
        out.push(self.path_id);
        out.push(self.priority as u8);
        out.extend_from_slice(&tag);
        out.extend_from_slice(&self.session_id);
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&len_u16.to_be_bytes());
        out.extend_from_slice(&self.payload);
        let mac = compute_dtn_mac(circle_key, circle_id, &out);
        out.extend_from_slice(&mac);
        Ok(out)
    }

    pub(super) fn decode_verified(
        buf: &[u8],
        circle_key: &CircleRootKey,
        circle_id: &str,
    ) -> Result<Self, RoamError> {
        if buf.len() < DTN_WIRE_HEADER_LEN + DTN_WIRE_MAC_LEN {
            return Err(RoamError::MalformedFrame("truncated dtn frame"));
        }
        if buf[0..4] != DTN_WIRE_MAGIC || buf[4] != DTN_WIRE_VERSION {
            return Err(RoamError::MalformedFrame("invalid dtn magic/version"));
        }
        let kind = DtnWireKind::from_u8(buf[5])
            .ok_or(RoamError::MalformedFrame("unknown dtn frame kind"))?;
        let path_id = buf[6];
        let priority = DtnPriority::from_u8(buf[7])
            .ok_or(RoamError::MalformedFrame("unknown dtn priority"))?;
        let payload_len = u16::from_be_bytes([buf[40], buf[41]]) as usize;
        let body_end = DTN_WIRE_HEADER_LEN + payload_len;
        if payload_len > MAX_ROAM_PAYLOAD_BYTES || buf.len() != body_end + DTN_WIRE_MAC_LEN {
            return Err(RoamError::MalformedFrame("invalid dtn payload length"));
        }

        let mut mac = [0u8; DTN_WIRE_MAC_LEN];
        mac.copy_from_slice(&buf[body_end..]);
        let expected_tag = derive_roam_circle_tag(circle_key, circle_id);
        let mac_ok = verify_dtn_mac(circle_key, circle_id, &buf[..body_end], &mac);
        let tag_ok = ct_eq_8(&buf[8..16], &expected_tag);
        if !tag_ok {
            return Err(RoamError::CrossCircleRejected);
        }
        if !mac_ok {
            return Err(RoamError::InvalidAuth);
        }

        let mut session_id = [0u8; 16];
        session_id.copy_from_slice(&buf[16..32]);
        let seq = u64::from_be_bytes([
            buf[32], buf[33], buf[34], buf[35], buf[36], buf[37], buf[38], buf[39],
        ]);
        Ok(Self {
            kind,
            path_id,
            priority,
            session_id,
            seq,
            payload: buf[DTN_WIRE_HEADER_LEN..body_end].to_vec(),
        })
    }
}

fn compute_dtn_mac(circle_key: &CircleRootKey, circle_id: &str, body: &[u8]) -> [u8; 32] {
    let mut auth = Vec::with_capacity(DTN_WIRE_MAC_DOMAIN.len() + body.len());
    auth.extend_from_slice(DTN_WIRE_MAC_DOMAIN);
    auth.extend_from_slice(body);
    circle_key.authenticate_frame(circle_id, &auth)
}

fn verify_dtn_mac(
    circle_key: &CircleRootKey,
    circle_id: &str,
    body: &[u8],
    mac: &[u8; 32],
) -> bool {
    let mut auth = Vec::with_capacity(DTN_WIRE_MAC_DOMAIN.len() + body.len());
    auth.extend_from_slice(DTN_WIRE_MAC_DOMAIN);
    auth.extend_from_slice(body);
    circle_key.verify_frame(circle_id, &auth, mac)
}

fn ct_eq_8(a: &[u8], b: &[u8; 8]) -> bool {
    if a.len() != 8 {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..8 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}
