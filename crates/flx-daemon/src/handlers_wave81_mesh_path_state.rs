//! Bounded per-peer transport path telemetry state for Wave 81A (`mesh.path_status` & `mesh.path_probe`).
//!
//! Tracks real `RelayDirectUpgradeSession` / `UdpPathProber` upgrade & fallback transitions
//! per `(circle_id, peer_id)` with hard circle isolation and peer revocation enforcement.

use std::collections::{BTreeMap, BTreeSet};

use flx_core::{GuardrailError, JsonObj, is_valid_peer_id};
use flx_mesh::{CircleView, PERSONAL_CIRCLE_ID, PathTier, validate_circle_slug};
use serde::Serialize;
use serde_json::Value;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];
const PATH_STATUS_KEYS: &[&str] = &["peer_id", "circle_id"];
const PATH_PROBE_KEYS: &[&str] = &[
    "peer_id",
    "circle_id",
    "direct_addr",
    "relay_addr",
    "probe_rounds",
];
const DEFAULT_PROBE_ROUNDS: usize = 4;
const MAX_PROBE_ROUNDS: usize = 16;

/// Validated DTO for `mesh.path_status`.
pub(crate) struct PathStatusParams {
    pub peer_id: Option<String>,
    pub circle_id: Option<String>,
}

/// Validated DTO for `mesh.path_probe`.
pub(crate) struct PathProbeParams {
    pub peer_id: String,
    pub circle_id: String,
    pub direct_addr: Option<String>,
    pub relay_addr: Option<String>,
    pub probe_rounds: usize,
}

fn validate_opt_peer(raw: Option<String>) -> Result<Option<String>, GuardrailError> {
    match raw {
        None => Ok(None),
        Some(pid) if is_valid_peer_id(&pid) => Ok(Some(pid)),
        Some(_) => Err(GuardrailError::invalid_argument(
            "peer_id",
            "invalid peer_id",
        )),
    }
}

fn validate_opt_circle(raw: Option<String>) -> Result<Option<String>, GuardrailError> {
    match raw {
        None => Ok(None),
        Some(cid) => validate_circle_slug(&cid)
            .map(Some)
            .map_err(|m| GuardrailError::invalid_argument("circle_id", m)),
    }
}

pub(crate) fn find_peer_circle(
    circles: &[CircleView],
    circle_filter: Option<&str>,
    peer_id: &str,
) -> Result<CircleView, GuardrailError> {
    match circle_filter {
        Some(cid) => match circles.iter().find(|c| c.circle_id == cid) {
            None => Err(GuardrailError::not_found(cid)),
            Some(c) if !c.enabled => Err(GuardrailError::invalid_argument(
                "circle_id",
                "circle is disabled",
            )),
            Some(c) if !c.peers.iter().any(|cp| cp.peer_id == peer_id) => {
                Err(GuardrailError::not_found(peer_id))
            }
            Some(c) => Ok(c.clone()),
        },
        None => circles
            .iter()
            .find(|c| c.enabled && c.peers.iter().any(|cp| cp.peer_id == peer_id))
            .cloned()
            .ok_or_else(|| GuardrailError::not_found(peer_id)),
    }
}

pub(crate) fn parse_status_params(p: &Value) -> Result<PathStatusParams, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(PATH_STATUS_KEYS, RPC_META_KEYS)?;
    Ok(PathStatusParams {
        peer_id: validate_opt_peer(obj.opt_str("peer_id")?)?,
        circle_id: validate_opt_circle(obj.opt_str("circle_id")?)?,
    })
}

pub(crate) fn parse_probe_params(p: &Value) -> Result<PathProbeParams, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(PATH_PROBE_KEYS, RPC_META_KEYS)?;
    let peer_id = obj.req_str("peer_id")?;
    if !is_valid_peer_id(&peer_id) {
        return Err(GuardrailError::invalid_argument(
            "peer_id",
            "invalid peer_id",
        ));
    }
    let circle_id = validate_opt_circle(obj.opt_str("circle_id")?)?
        .unwrap_or_else(|| PERSONAL_CIRCLE_ID.to_string());
    let probe_rounds = match obj.get("probe_rounds") {
        None | Some(Value::Null) => DEFAULT_PROBE_ROUNDS,
        Some(v) => {
            let n = v.as_u64().ok_or_else(|| {
                GuardrailError::invalid_argument("probe_rounds", "expected integer 1..=16")
            })?;
            if n == 0 || n > MAX_PROBE_ROUNDS as u64 {
                return Err(GuardrailError::invalid_argument(
                    "probe_rounds",
                    "probe_rounds must be 1..=16",
                ));
            }
            n as usize
        }
    };
    Ok(PathProbeParams {
        peer_id,
        circle_id,
        direct_addr: obj.opt_str("direct_addr")?,
        relay_addr: obj.opt_str("relay_addr")?,
        probe_rounds,
    })
}

/// Hard cap on tracked `(circle_id, peer_id)` path records (evicts oldest updated entry).
pub const MAX_TRACKED_MESH_PATHS: usize = 256;
const MAX_REVOKED_PEERS: usize = 1024;
const SESSION_DOMAIN_PREFIX: &[u8] = b"flx.wave81.mesh.upgrade.session.v1:";

/// Derive a deterministic 16-byte `RelayDirectUpgradeSession` ID bound to `(circle_id, peer_id)`.
pub fn mesh_upgrade_session_id(circle_id: &str, peer_id: &str) -> [u8; 16] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(SESSION_DOMAIN_PREFIX);
    hasher.update(&(circle_id.len() as u32).to_be_bytes());
    hasher.update(circle_id.as_bytes());
    hasher.update(&(peer_id.len() as u32).to_be_bytes());
    hasher.update(peer_id.as_bytes());
    let digest = hasher.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest.as_bytes()[..16]);
    out
}

/// Canonical transport path label exposed by `mesh.path_status` / `mesh.path_probe`.
pub(crate) const fn path_tier_label(tier: PathTier) -> &'static str {
    match tier {
        PathTier::LanDirect | PathTier::P2pPunch => "direct",
        PathTier::RelayFallback => "relay",
    }
}

/// Convert measured microseconds into honest ceiling milliseconds (`>= 1` when `samples > 0`).
pub(crate) fn measured_rtt_ms(rtt_us: u64, samples: u64) -> Option<u32> {
    if samples == 0 {
        return None;
    }
    let ceil_ms = rtt_us.div_ceil(1_000).clamp(1, u32::MAX as u64) as u32;
    Some(ceil_ms)
}

/// Read-only per-peer transport path record (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PeerPathRecord {
    pub peer_id: String,
    pub circle_id: String,
    pub active_path: String,
    pub path_tier: String,
    pub rtt_ms: Option<u32>,
    pub p50_rtt_ms: Option<u32>,
    pub p99_rtt_ms: Option<u32>,
    pub upgrade_count: u64,
    pub fallback_count: u64,
    pub control_frames_delivered: u64,
    pub zero_control_loss: bool,
    pub last_switch_ms: Option<u64>,
    #[serde(skip_serializing)]
    pub(crate) updated_at_ms: u64,
}

impl PeerPathRecord {
    pub fn initial_relay(circle_id: &str, peer_id: &str) -> Self {
        Self {
            peer_id: peer_id.to_string(),
            circle_id: circle_id.to_string(),
            active_path: "relay".to_string(),
            path_tier: PathTier::RelayFallback.as_str().to_string(),
            rtt_ms: None,
            p50_rtt_ms: None,
            p99_rtt_ms: None,
            upgrade_count: 0,
            fallback_count: 0,
            control_frames_delivered: 0,
            zero_control_loss: true,
            last_switch_ms: None,
            updated_at_ms: 0,
        }
    }
}

/// Outcome fields merged into `MeshPathTracker` after a real async UDP probe.
#[derive(Debug, Clone)]
pub(crate) struct ProbeStateUpdate {
    pub circle_id: String,
    pub peer_id: String,
    pub active_tier: PathTier,
    pub p50_rtt_ms: Option<u32>,
    pub p99_rtt_ms: Option<u32>,
    pub promotions_delta: u64,
    pub fallbacks_delta: u64,
    pub control_delivered_delta: u64,
    pub zero_control_loss: bool,
    pub switched: bool,
    pub now_ms: u64,
}

/// Bounded in-memory tracker for peer transport paths and revoked peer IDs.
#[derive(Debug, Default)]
pub struct MeshPathTracker {
    records: BTreeMap<(String, String), PeerPathRecord>,
    revoked_peers: BTreeSet<String>,
}

impl MeshPathTracker {
    pub fn is_peer_revoked(&self, peer_id: &str) -> bool {
        self.revoked_peers.contains(peer_id)
    }

    pub fn revoke_peer(&mut self, peer_id: &str) -> usize {
        if self.revoked_peers.len() >= MAX_REVOKED_PEERS
            && let Some(first) = self.revoked_peers.iter().next().cloned()
        {
            self.revoked_peers.remove(&first);
        }
        self.revoked_peers.insert(peer_id.to_string());
        let before = self.records.len();
        self.records.retain(|(_, pid), _| pid != peer_id);
        before.saturating_sub(self.records.len())
    }

    pub fn get_or_default(&self, circle_id: &str, peer_id: &str) -> PeerPathRecord {
        self.records
            .get(&(circle_id.to_string(), peer_id.to_string()))
            .cloned()
            .unwrap_or_else(|| PeerPathRecord::initial_relay(circle_id, peer_id))
    }

    pub(crate) fn mark_probing(&mut self, circle_id: &str, peer_id: &str, now_ms: u64) -> String {
        let key = (circle_id.to_string(), peer_id.to_string());
        self.evict_if_full(&key);
        let entry = self
            .records
            .entry(key)
            .or_insert_with(|| PeerPathRecord::initial_relay(circle_id, peer_id));
        let prev = entry.active_path.clone();
        entry.active_path = "probing".to_string();
        entry.updated_at_ms = now_ms;
        prev
    }

    pub(crate) fn apply_probe_update(&mut self, upd: ProbeStateUpdate) -> PeerPathRecord {
        let key = (upd.circle_id.clone(), upd.peer_id.clone());
        self.evict_if_full(&key);
        let entry = self
            .records
            .entry(key)
            .or_insert_with(|| PeerPathRecord::initial_relay(&upd.circle_id, &upd.peer_id));
        entry.active_path = path_tier_label(upd.active_tier).to_string();
        entry.path_tier = upd.active_tier.as_str().to_string();
        entry.rtt_ms = upd.p50_rtt_ms;
        entry.p50_rtt_ms = upd.p50_rtt_ms;
        entry.p99_rtt_ms = upd.p99_rtt_ms;
        entry.upgrade_count = entry.upgrade_count.saturating_add(upd.promotions_delta);
        entry.fallback_count = entry.fallback_count.saturating_add(upd.fallbacks_delta);
        entry.control_frames_delivered = entry
            .control_frames_delivered
            .saturating_add(upd.control_delivered_delta);
        entry.zero_control_loss = entry.zero_control_loss && upd.zero_control_loss;
        if upd.switched {
            entry.last_switch_ms = Some(upd.now_ms);
        }
        entry.updated_at_ms = upd.now_ms;
        entry.clone()
    }

    fn evict_if_full(&mut self, incoming: &(String, String)) {
        if self.records.contains_key(incoming) || self.records.len() < MAX_TRACKED_MESH_PATHS {
            return;
        }
        if let Some(oldest) = self
            .records
            .iter()
            .min_by_key(|(_, rec)| rec.updated_at_ms)
            .map(|(k, _)| k.clone())
        {
            self.records.remove(&oldest);
        }
    }
}
