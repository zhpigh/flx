//! Strict 64-frame sliding anti-replay and anti-reorder window for E2E AEAD sessions.
//!
//! Security model (WireGuard/RFC 6479 style 64-bit sliding bitmap):
//! - Duplicate sequence numbers (`seq` already marked in window) -> `Err(ReplayError::ReplayDetected)`.
//! - Stale frames older than `max_seq - 63` -> `Err(ReplayError::OutOfWindow)`.
//! - Unseen frames within `[max_seq - 63, max_seq]` (mild reordering) -> accepted and marked;
//!   any subsequent replay of that sequence number is rejected.
//! - Callers decrypting AEAD MUST call `check(seq)` before/with decryption and `commit(seq)`
//!   ONLY after AEAD authentication succeeds, preventing forged high-seq DoS window poisoning.

use thiserror::Error;

pub const REPLAY_WINDOW_BITS: u64 = 64;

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
