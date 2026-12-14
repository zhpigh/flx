//! Strict 64-frame sliding anti-replay and anti-reorder window for E2E AEAD sessions.
//!
//! Security model (WireGuard/RFC 6479 style 64-bit sliding bitmap):
//! - Duplicate sequence numbers (`seq` already marked in window) -> `Err(ReplayError::ReplayDetected)`.
//! - Stale frames older than `max_seq - 63` -> `Err(ReplayError::OutOfWindow)`.
//! - Unseen frames within `[max_seq - 63, max_seq]` (mild reordering) -> accepted and marked;
//!   any subsequent replay of that sequence number is rejected.
//! - Callers decrypting AEAD MUST call `check(seq)` before/with decryption and `commit(seq)`
//!   ONLY after AEAD authentication succeeds, preventing forged high-seq DoS window poisoning.

use std::collections::HashMap;

use thiserror::Error;

pub const REPLAY_WINDOW_BITS: u64 = 64;
pub const DEFAULT_MAX_REPLAY_WINDOWS: usize = 256;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum ReplayError {
    #[error("sequence number 0 is invalid")]
    ZeroSequence,
    #[error("replay detected for sequence {seq}")]
    ReplayDetected { seq: u64 },
    #[error("sequence {seq} is older than 64-frame window floor {floor}")]
    OutOfWindow { seq: u64, floor: u64 },
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ReplayWindow {
    max_seq: u64,
    bitmap: u64,
}

impl ReplayWindow {
    pub const fn new() -> Self {
        Self {
            max_seq: 0,
            bitmap: 0,
        }
    }

    pub const fn max_seq(&self) -> u64 {
        self.max_seq
    }

    /// Read-only validation before AEAD decryption (does not mutate window state).
    pub const fn check(&self, seq: u64) -> Result<(), ReplayError> {
        if seq == 0 {
            return Err(ReplayError::ZeroSequence);
        }
        if self.max_seq == 0 || seq > self.max_seq {
            return Ok(());
        }
        let diff = self.max_seq - seq;
        if diff >= REPLAY_WINDOW_BITS {
            return Err(ReplayError::OutOfWindow {
                seq,
                floor: self.max_seq - (REPLAY_WINDOW_BITS - 1),
            });
        }
        if (self.bitmap & (1u64 << diff)) != 0 {
            return Err(ReplayError::ReplayDetected { seq });
        }
        Ok(())
    }

    /// Commit an authenticated sequence number into the sliding window.
    pub fn commit(&mut self, seq: u64) {
        if seq == 0 {
            return;
        }
        if self.max_seq == 0 {
            self.max_seq = seq;
            self.bitmap = 1;
        } else if seq > self.max_seq {
            let shift = seq - self.max_seq;
            self.bitmap = if shift >= REPLAY_WINDOW_BITS {
                1
            } else {
                (self.bitmap << shift) | 1
            };
            self.max_seq = seq;
        } else {
            let diff = self.max_seq - seq;
            if diff < REPLAY_WINDOW_BITS {
                self.bitmap |= 1u64 << diff;
            }
        }
    }

    /// Atomically validate and accept `seq`.
    pub fn check_and_accept(&mut self, seq: u64) -> Result<(), ReplayError> {
        self.check(seq)?;
        self.commit(seq);
        Ok(())
    }
}

/// Bounded per-`(src_tag, session_salt)` replay table using LRU eviction (P2-2: never wipes all peers).
#[derive(Debug, Clone)]
pub struct ReplayWindowTable {
    max_entries: usize,
    tick: u64,
    windows: HashMap<([u8; 8], [u8; 4]), (ReplayWindow, u64)>,
}

impl Default for ReplayWindowTable {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_REPLAY_WINDOWS)
    }
}

impl ReplayWindowTable {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            tick: 0,
            windows: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn check(&self, key: ([u8; 8], [u8; 4]), seq: u64) -> Result<(), ReplayError> {
        if let Some((win, _)) = self.windows.get(&key) {
            win.check(seq)
        } else if seq == 0 {
            Err(ReplayError::ZeroSequence)
        } else {
            Ok(())
        }
    }

    pub fn commit(&mut self, key: ([u8; 8], [u8; 4]), seq: u64) {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        if self.windows.len() >= self.max_entries
            && !self.windows.contains_key(&key)
            && let Some(&oldest) = self
                .windows
                .iter()
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, _)| k)
        {
            self.windows.remove(&oldest);
        }
        let entry = self
            .windows
            .entry(key)
            .or_insert_with(|| (ReplayWindow::new(), tick));
        entry.0.commit(seq);
        entry.1 = tick;
    }
}
