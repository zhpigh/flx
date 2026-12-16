//! Hybrid Logical Clock (HLC) for deterministic causal ordering in `ori` CRDT sync.
//!
//! Total ordering is defined lexicographically by `(physical_ms, logical, node_id)`,
//! guaranteeing commutative, associative, and idempotent LWW tie-breaking across devices
//! without centralized coordination.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::OriSyncError;

/// Default maximum tolerated forward physical drift from a remote peer (60 seconds).
pub const DEFAULT_MAX_CLOCK_DRIFT_MS: u64 = 60_000;

/// Immutable Hybrid Logical Clock timestamp with deterministic total order.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HlcTimestamp {
    pub physical_ms: u64,
    pub logical: u32,
    pub node_id: String,
}

impl HlcTimestamp {
    pub fn new(physical_ms: u64, logical: u32, node_id: impl Into<String>) -> Self {
        Self {
            physical_ms,
            logical,
            node_id: node_id.into(),
        }
    }

    /// Canonical wire string representation (`<physical_ms>:<logical>:<node_id>`).
    pub fn to_canonical_string(&self) -> String {
        format!("{}:{}:{}", self.physical_ms, self.logical, self.node_id)
    }

    /// Parse a canonical wire HLC string.
    pub fn parse_canonical(raw: &str) -> Result<Self, OriSyncError> {
        let mut parts = raw.splitn(3, ':');
        let phys_str = parts
            .next()
            .ok_or_else(|| OriSyncError::MalformedFrame("missing physical_ms".into()))?;
        let log_str = parts
            .next()
            .ok_or_else(|| OriSyncError::MalformedFrame("missing logical counter".into()))?;
        let node = parts
            .next()
            .ok_or_else(|| OriSyncError::MalformedFrame("missing node_id".into()))?;
        if node.is_empty() {
            return Err(OriSyncError::MalformedFrame("empty node_id".into()));
        }
        let physical_ms = phys_str
            .parse::<u64>()
            .map_err(|_| OriSyncError::MalformedFrame("invalid physical_ms".into()))?;
        let logical = log_str
            .parse::<u32>()
            .map_err(|_| OriSyncError::MalformedFrame("invalid logical counter".into()))?;
        Ok(Self {
            physical_ms,
            logical,
            node_id: node.to_string(),
        })
    }
}

impl Ord for HlcTimestamp {
    fn cmp(&self, other: &Self) -> Ordering {
        self.physical_ms
            .cmp(&other.physical_ms)
            .then_with(|| self.logical.cmp(&other.logical))
            .then_with(|| self.node_id.cmp(&other.node_id))
    }
}

impl PartialOrd for HlcTimestamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Local Hybrid Logical Clock state machine for one device/node.
#[derive(Debug, Clone)]
pub struct HlcClock {
    node_id: String,
    last_physical_ms: u64,
    last_logical: u32,
    max_drift_ms: u64,
}

impl HlcClock {
    pub fn new(node_id: impl Into<String>, initial_physical_ms: u64) -> Result<Self, OriSyncError> {
        let node_id = node_id.into();
        if node_id.trim().is_empty() || node_id.len() > 128 {
            return Err(OriSyncError::InvalidActor(
                "node_id must be 1..=128 non-empty chars".into(),
            ));
        }
        Ok(Self {
            node_id,
            last_physical_ms: initial_physical_ms,
            last_logical: 0,
            max_drift_ms: DEFAULT_MAX_CLOCK_DRIFT_MS,
        })
    }

    pub fn with_max_drift_ms(mut self, max_drift_ms: u64) -> Self {
        self.max_drift_ms = max_drift_ms;
        self
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// Generate a strictly greater local timestamp for a new mutation at `now_ms`.
    pub fn tick(&mut self, now_ms: u64) -> HlcTimestamp {
        if now_ms > self.last_physical_ms {
            self.last_physical_ms = now_ms;
            self.last_logical = 0;
        } else {
            self.last_logical = self.last_logical.saturating_add(1);
        }
        HlcTimestamp {
            physical_ms: self.last_physical_ms,
            logical: self.last_logical,
            node_id: self.node_id.clone(),
        }
    }

    /// Observe a remote HLC timestamp and advance local clock while enforcing drift bounds.
    pub fn observe(
        &mut self,
        remote: &HlcTimestamp,
        now_ms: u64,
    ) -> Result<HlcTimestamp, OriSyncError> {
        if remote.physical_ms > now_ms.saturating_add(self.max_drift_ms) {
            return Err(OriSyncError::ClockDriftExceeded);
        }
        let max_phys = self.last_physical_ms.max(remote.physical_ms).max(now_ms);
        if max_phys == self.last_physical_ms && max_phys == remote.physical_ms {
            self.last_logical = self.last_logical.max(remote.logical).saturating_add(1);
        } else if max_phys == self.last_physical_ms {
            self.last_logical = self.last_logical.saturating_add(1);
        } else if max_phys == remote.physical_ms {
            self.last_physical_ms = max_phys;
            self.last_logical = remote.logical.saturating_add(1);
        } else {
            self.last_physical_ms = max_phys;
            self.last_logical = 0;
        }
        Ok(HlcTimestamp {
            physical_ms: self.last_physical_ms,
            logical: self.last_logical,
            node_id: self.node_id.clone(),
        })
    }

    pub fn current(&self) -> HlcTimestamp {
        HlcTimestamp {
            physical_ms: self.last_physical_ms,
            logical: self.last_logical,
            node_id: self.node_id.clone(),
        }
    }
}
