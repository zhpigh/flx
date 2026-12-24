//! L3 FLX-100 Zero-Oracle Anti-Active-Probing Guard (`ZeroOracleProbeGuard`).
//!
//! Defeats state-level active probing by guaranteeing that unknown, malformed, truncated,
//! replayed, expired, or bad-signature handshakes NEVER emit protocol-identifying error codes
//! or early-exit timing differentials. Every invalid probe executes the same constant-time
//! cryptographic verification path and terminates uniformly via `SilentDrop` or `LegitFallback`.

use std::collections::VecDeque;
use std::fmt;
use std::io::{Error, ErrorKind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use constant_time_eq::constant_time_eq_32;
use flx_core::VecMap;
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;
use zeroize::Zeroize;

pub const ZERO_ORACLE_NONCE_LEN: usize = 16;
pub const ZERO_ORACLE_TS_LEN: usize = 8;
pub const ZERO_ORACLE_MAC_LEN: usize = 32;
pub const ZERO_ORACLE_HEADER_LEN: usize =
    ZERO_ORACLE_NONCE_LEN + ZERO_ORACLE_TS_LEN + ZERO_ORACLE_MAC_LEN;
pub const MAX_ZERO_ORACLE_HANDSHAKE_LEN: usize = 4096;
pub const DEFAULT_PROBE_REPLAY_WINDOW_SECS: u64 = 60;
pub const DEFAULT_PROBE_REPLAY_CACHE: usize = 4096;

const HANDSHAKE_MAC_DOMAIN: &[u8] = b"flx-zero-oracle-v1-handshake-mac";

/// Uniform deflection policy executed for every non-authentic probe packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeDefensePolicy {
    /// Drop silently without writing any bytes back to the prober.
    SilentDrop,
    /// Seamlessly respond with a realistic decoy payload (e.g. standard static HTTP page).
    LegitFallback(Vec<u8>),
}

impl ProbeDefensePolicy {
    /// Default realistic HTTP/1.1 decoy response indistinguishable from a standard web server.
    pub fn legit_http_fallback() -> Self {
        let body = "<!doctype html><html><head><title>Welcome</title></head><body><h1>OK</h1></body></html>";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        Self::LegitFallback(resp.into_bytes())
    }

    pub const fn mode_name(&self) -> &'static str {
        match self {
            Self::SilentDrop => "silent_drop",
            Self::LegitFallback(_) => "legit_fallback",
        }
    }
}

/// Outcome of evaluating an inbound handshake packet.
/// Notice invalid probes NEVER expose why they failed (no oracle leakage).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeVerdict {
    Authentic { nonce: [u8; 16], payload: Vec<u8> },
    SilentDrop,
    LegitFallback(Vec<u8>),
}

/// Read-only operational metrics for `ZeroOracleProbeGuard` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProbeGuardStats {
    pub authentic_total: u64,
    pub deflected_total: u64,
    pub replay_cache_len: usize,
    pub policy_mode: &'static str,
}

#[derive(Debug, Default)]
struct ReplayNonceCache {
    order: VecDeque<[u8; 16]>,
    set: VecMap<[u8; 16], ()>,
}

impl ReplayNonceCache {
    fn contains(&self, nonce: &[u8; 16]) -> bool {
        self.set.contains_key(nonce)
    }

    fn insert(&mut self, nonce: [u8; 16], max_entries: usize) {
        if self.set.insert(nonce, ()).is_none() {
            self.order.push_back(nonce);
            while self.order.len() > max_entries {
                if let Some(oldest) = self.order.pop_front() {
                    self.set.remove(&oldest);
                }
            }
        }
    }

    fn len(&self) -> usize {
        self.set.len()
    }
}

/// Constant-time anti-active-probing handshake guard with bounded replay defense.
pub struct ZeroOracleProbeGuard {
    key: [u8; 32],
    policy: ProbeDefensePolicy,
    replay_window_secs: u64,
    max_replay_cache: usize,
    replay_cache: Mutex<ReplayNonceCache>,
    authentic_total: AtomicU64,
    deflected_total: AtomicU64,
}

impl fmt::Debug for ZeroOracleProbeGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZeroOracleProbeGuard")
            .field("policy_mode", &self.policy.mode_name())
            .field("replay_window_secs", &self.replay_window_secs)
            .field("max_replay_cache", &self.max_replay_cache)
            .finish_non_exhaustive()
    }
}

impl Drop for ZeroOracleProbeGuard {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl ZeroOracleProbeGuard {
    pub fn new(key: [u8; 32], policy: ProbeDefensePolicy) -> Self {
        Self::with_limits(
            key,
            policy,
            DEFAULT_PROBE_REPLAY_WINDOW_SECS,
            DEFAULT_PROBE_REPLAY_CACHE,
        )
    }

    pub fn with_limits(
        key: [u8; 32],
        policy: ProbeDefensePolicy,
        replay_window_secs: u64,
        max_replay_cache: usize,
    ) -> Self {
        Self {
            key,
            policy,
            replay_window_secs,
            max_replay_cache: max_replay_cache.max(1),
            replay_cache: Mutex::new(ReplayNonceCache::default()),
            authentic_total: AtomicU64::new(0),
            deflected_total: AtomicU64::new(0),
        }
    }

    /// Construct an authentic handshake packet bound to `key` and `now_unix_secs`.
    pub fn seal_handshake(
        key: &[u8; 32],
        now_unix_secs: u64,
        payload: &[u8],
    ) -> Result<Vec<u8>, Error> {
        if ZERO_ORACLE_HEADER_LEN + payload.len() > MAX_ZERO_ORACLE_HANDSHAKE_LEN {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "handshake payload exceeds zero-oracle cap",
            ));
        }
        let mut nonce = [0u8; ZERO_ORACLE_NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
        let ts_bytes = now_unix_secs.to_be_bytes();
        let mac = compute_handshake_mac(key, &nonce, &ts_bytes, payload);

        let mut out = Vec::with_capacity(ZERO_ORACLE_HEADER_LEN + payload.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ts_bytes);
        out.extend_from_slice(&mac);
        out.extend_from_slice(payload);
        Ok(out)
    }

    /// Evaluate an untrusted wire packet in constant time without distinguishing failure modes.
    pub fn evaluate_handshake(&self, packet: &[u8], now_unix_secs: u64) -> ProbeVerdict {
        let len_ok =
            packet.len() >= ZERO_ORACLE_HEADER_LEN && packet.len() <= MAX_ZERO_ORACLE_HANDSHAKE_LEN;

        let mut nonce = [0u8; ZERO_ORACLE_NONCE_LEN];
        let mut ts_bytes = [0u8; ZERO_ORACLE_TS_LEN];
        let mut wire_mac = [0u8; ZERO_ORACLE_MAC_LEN];
        let payload: &[u8] = if len_ok {
            nonce.copy_from_slice(&packet[0..16]);
            ts_bytes.copy_from_slice(&packet[16..24]);
            wire_mac.copy_from_slice(&packet[24..56]);
            &packet[56..]
        } else {
            &[]
        };

        // Always execute the exact same keyed BLAKE3 + constant-time 32-byte compare even for
        // malformed/short packets so no early-exit timing oracle exists.
        let expected_mac = compute_handshake_mac(&self.key, &nonce, &ts_bytes, payload);
        let mac_ok = constant_time_eq_32(&expected_mac, &wire_mac);

        let ts = u64::from_be_bytes(ts_bytes);
        let skew = now_unix_secs.abs_diff(ts);
        let ts_ok = skew <= self.replay_window_secs;

        let mut cache = self
            .replay_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let not_replayed = !cache.contains(&nonce);

        let accepted = (len_ok as u8) & (mac_ok as u8) & (ts_ok as u8) & (not_replayed as u8);
        if accepted == 1 {
            cache.insert(nonce, self.max_replay_cache);
            drop(cache);
            self.authentic_total.fetch_add(1, Ordering::Relaxed);
            return ProbeVerdict::Authentic {
                nonce,
                payload: payload.to_vec(),
            };
        }
        drop(cache);

        self.deflected_total.fetch_add(1, Ordering::Relaxed);
        match &self.policy {
            ProbeDefensePolicy::SilentDrop => ProbeVerdict::SilentDrop,
            ProbeDefensePolicy::LegitFallback(resp) => ProbeVerdict::LegitFallback(resp.clone()),
        }
    }

    /// Inspect an incoming async TCP stream: authentic handshakes return `Ok(Some(payload))`,
    /// while all unknown/malformed/replayed/wrong-MAC probes are uniformly deflected.
    pub async fn inspect_stream<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        stream: &mut S,
        now_unix_secs: u64,
        read_timeout: Duration,
    ) -> Result<Option<Vec<u8>>, Error> {
        let mut buf = vec![0u8; MAX_ZERO_ORACLE_HANDSHAKE_LEN];
        let n = match timeout(read_timeout, stream.read(&mut buf)).await {
            Ok(Ok(n)) => n,
            Ok(Err(_)) | Err(_) => 0,
        };
        match self.evaluate_handshake(&buf[..n], now_unix_secs) {
            ProbeVerdict::Authentic { payload, .. } => Ok(Some(payload)),
            ProbeVerdict::SilentDrop => {
                let _ = stream.shutdown().await;
                Ok(None)
            }
            ProbeVerdict::LegitFallback(resp) => {
                let _ = stream.write_all(&resp).await;
                let _ = stream.flush().await;
                let _ = stream.shutdown().await;
                Ok(None)
            }
        }
    }

    pub fn stats(&self) -> ProbeGuardStats {
        let cache_len = self
            .replay_cache
            .lock()
            .map(|c| c.len())
            .unwrap_or_default();
        ProbeGuardStats {
            authentic_total: self.authentic_total.load(Ordering::Relaxed),
            deflected_total: self.deflected_total.load(Ordering::Relaxed),
            replay_cache_len: cache_len,
            policy_mode: self.policy.mode_name(),
        }
    }
}

fn compute_handshake_mac(
    key: &[u8; 32],
    nonce: &[u8; 16],
    ts_bytes: &[u8; 8],
    payload: &[u8],
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(HANDSHAKE_MAC_DOMAIN);
    hasher.update(nonce);
    hasher.update(ts_bytes);
    hasher.update(payload);
    *hasher.finalize().as_bytes()
}
