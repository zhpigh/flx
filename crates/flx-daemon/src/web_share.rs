//! On-demand self-destructing `< 15 KB` zero-dependency one-time PIN Web Share server.
//!
//! Security invariants:
//! - Disabled by default; started ONLY via Human-only `transfer.web_share` RPC on dynamic port `0`
//!   (loopback-only unless Human explicitly sets `bind_lan: true`; TLS/QUIC mTLS scheduled for Wave 15B).
//! - L-014 / P1-1: Manual redacted `fmt::Debug` on `WebShareCreated` & `WebShareState` (never prints
//!   plaintext PIN or verifier). Plaintext 6-digit PIN is returned ONCE and zeroized.
//! - P1-3: Single-mutex atomic PIN check + lockout (strictly <= 5 attempts even under concurrency),
//!   auth-only idle extension + hard absolute session lifetime.
//! - RSI #10: strictly confined to `sandbox_root` via `resolve_confined_path` + `O_NOFOLLOW`.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use constant_time_eq::constant_time_eq;
use flx_mesh::{
    TransferError, open_regular_file_nofollow, resolve_confined_path, validate_safe_rel_path,
};
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

use crate::web_share_http::handle_http_conn;
pub use crate::web_share_ui::{
    DEFAULT_WEB_SHARE_IDLE_SECS, MAX_WEB_SHARE_IDLE_SECS, MAX_WEB_SHARE_PIN_ATTEMPTS,
    WebShareCreated, WebShareMode, WebShareStatusView,
};
use crate::web_share_ui::{
    MAX_WEB_SHARE_HTML_BYTES, WEB_SHARE_HTML, derive_pin_fingerprint, derive_pin_verifier,
    generate_session_id, generate_six_digit_pin,
};

pub const MAX_WEB_SHARE_CONNS: usize = 8;
pub const MAX_WEB_SHARE_CONNS_PER_IP: usize = 4;

pub(crate) enum PinCheckOutcome {
    Authorized,
    AlreadyConsumed,
    Invalid { attempts_remaining: u32 },
}

struct PinAuthState {
    verifier: Zeroizing<[u8; 32]>,
    failed_attempts: u32,
    locked: bool,
    consumed: bool,
}

pub(crate) struct WebShareState {
    pub session_id: String,
    pub mode: WebShareMode,
    pub sandbox_root: PathBuf,
    pub download_rel_path: Option<String>,
    pub listen_addr: SocketAddr,
    pub pin_fingerprint_sha256: String,
    pub transport_security: &'static str,
    pin_guard: Mutex<PinAuthState>,
    pub active: AtomicBool,
    pub failed_attempts: AtomicU32,
    pub idle_timeout_secs: u64,
    pub created_at: Instant,
    pub max_lifetime: Duration,
    pub last_activity: Mutex<Instant>,
    pub destroy_reason: Mutex<Option<String>>,
    destroy_tx: watch::Sender<bool>,
}

impl fmt::Debug for WebShareState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebShareState")
            .field("session_id", &self.session_id)
            .field("mode", &self.mode)
            .field("listen_addr", &self.listen_addr)
            .field("pin_fingerprint_sha256", &self.pin_fingerprint_sha256)
            .field("pin_verifier", &"[REDACTED]")
            .field("active", &self.active.load(Ordering::Acquire))
            .field(
                "failed_attempts",
                &self.failed_attempts.load(Ordering::Acquire),
            )
            .field("idle_timeout_secs", &self.idle_timeout_secs)
            .field("transport_security", &self.transport_security)
            .finish()
    }
}

impl WebShareState {
    /// Atomically verify PIN, enforce <= 5 attempt lockout, and claim single-use token (P1-3).
    pub(crate) fn verify_and_consume_pin(&self, candidate: &str) -> PinCheckOutcome {
        let cand_hash = derive_pin_verifier(&self.session_id, candidate);
        let mut lockout_now = false;
        let outcome = {
            let Ok(mut g) = self.pin_guard.lock() else {
                return PinCheckOutcome::Invalid {
                    attempts_remaining: 0,
                };
            };
            if !self.active.load(Ordering::Acquire) || g.locked {
                return PinCheckOutcome::Invalid {
                    attempts_remaining: 0,
                };
            }
            // P1-3: Always verify PIN in constant time BEFORE checking `g.consumed` (no unauth oracle).
            if constant_time_eq(&cand_hash, &g.verifier[..]) {
                if g.consumed {
                    PinCheckOutcome::AlreadyConsumed
                } else {
                    g.consumed = true;
                    PinCheckOutcome::Authorized
                }
            } else {
                g.failed_attempts = g.failed_attempts.saturating_add(1);
                self.failed_attempts
                    .store(g.failed_attempts, Ordering::Release);
                let rem = MAX_WEB_SHARE_PIN_ATTEMPTS.saturating_sub(g.failed_attempts);
                if g.failed_attempts >= MAX_WEB_SHARE_PIN_ATTEMPTS {
                    g.locked = true;
                    g.verifier.fill(0);
                    lockout_now = true;
                }
                PinCheckOutcome::Invalid {
                    attempts_remaining: rem,
                }
            }
        };
        if matches!(outcome, PinCheckOutcome::Authorized) {
            self.touch_authenticated();
        }
        if lockout_now {
            self.trigger_destroy("pin_lockout");
        }
        outcome
    }

    pub(crate) fn trigger_destroy(&self, reason: &str) {
        self.active.store(false, Ordering::Release);
        if let Ok(mut g) = self.pin_guard.lock() {
            g.locked = true;
            g.verifier.fill(0);
        }
        if let Ok(mut r) = self.destroy_reason.lock()
            && r.is_none()
        {
            *r = Some(reason.to_string());
        }
        let _ = self.destroy_tx.send(true);
    }

    /// Extend idle timer strictly on authenticated transfer progress (NEVER on unauthenticated TCP).
    pub(crate) fn touch_authenticated(&self) {
        if let Ok(mut g) = self.last_activity.lock() {
            *g = Instant::now();
        }
    }

    pub(crate) fn status_view(&self) -> WebShareStatusView {
        WebShareStatusView {
            active: self.active.load(Ordering::Acquire),
            session_id: Some(self.session_id.clone()),
            mode: Some(self.mode),
            listen_addr: Some(self.listen_addr.to_string()),
            port: Some(self.listen_addr.port()),
            rel_path: self.download_rel_path.clone(),
            pin_fingerprint_sha256: Some(self.pin_fingerprint_sha256.clone()),
            failed_pin_attempts: self.failed_attempts.load(Ordering::Acquire),
            max_pin_attempts: MAX_WEB_SHARE_PIN_ATTEMPTS,
            idle_timeout_secs: self.idle_timeout_secs,
            html_bytes: WEB_SHARE_HTML.len(),
            transport_security: self.transport_security.to_string(),
            destroy_reason: self.destroy_reason.lock().ok().and_then(|g| g.clone()),
        }
    }
}

/// Live handle to an active one-time PIN Web Share endpoint (`#[serde(skip)]` ephemeral isolation).
#[derive(Debug, Serialize)]
pub struct WebShareHandle {
    pub session_id: String,
    pub port: u16,
    #[serde(skip)]
    state: Arc<WebShareState>,
    #[serde(skip)]
    join: Option<JoinHandle<()>>,
}

impl WebShareHandle {
    /// Start an ephemeral one-time PIN Web Share listener on dynamic OS port `0`.
    pub async fn start(
        sandbox_root: PathBuf,
        mode: WebShareMode,
        download_rel_path: Option<String>,
        idle_timeout_secs: u64,
        bind_lan: bool,
    ) -> Result<(Self, WebShareCreated), TransferError> {
        debug_assert!(WEB_SHARE_HTML.len() < MAX_WEB_SHARE_HTML_BYTES);
        let validated_rel = match mode {
            WebShareMode::Download => {
                let raw = download_rel_path.ok_or_else(|| {
                    TransferError::UnsafePath("download mode requires sandboxed rel_path".into())
                })?;
                let clean = validate_safe_rel_path(&raw)?;
                let abs = resolve_confined_path(&sandbox_root, &clean)?;
                drop(open_regular_file_nofollow(&abs)?);
                Some(clean)
            }
            WebShareMode::Upload => {
                let meta = fs::symlink_metadata(&sandbox_root).map_err(|e| {
                    TransferError::UnsafePath(format!("sandbox root unavailable: {e}"))
                })?;
                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                    return Err(TransferError::SymlinkRefused(
                        "sandbox root must be a non-symlink directory".into(),
                    ));
                }
                None
            }
        };

        let idle_secs = idle_timeout_secs.clamp(1, MAX_WEB_SHARE_IDLE_SECS);
        let session_id = generate_session_id()?;
        let pin = generate_six_digit_pin()?;
        let verifier = derive_pin_verifier(&session_id, &pin);
        let pin_fp = derive_pin_fingerprint(&session_id, &pin);

        let (bind_ip, transport_security) = if bind_lan {
            (IpAddr::V4(Ipv4Addr::UNSPECIFIED), "lan_ephemeral_pin_http")
        } else {
            (IpAddr::V4(Ipv4Addr::LOCALHOST), "loopback_cleartext")
        };
        let listener = TcpListener::bind(SocketAddr::new(bind_ip, 0)).await?;
        let listen_addr = listener.local_addr()?;
        let (destroy_tx, mut destroy_rx) = watch::channel(false);
        let now = Instant::now();

        let state = Arc::new(WebShareState {
            session_id: session_id.clone(),
            mode,
            sandbox_root,
            download_rel_path: validated_rel.clone(),
            listen_addr,
            pin_fingerprint_sha256: pin_fp.clone(),
            transport_security,
            pin_guard: Mutex::new(PinAuthState {
                verifier: Zeroizing::new(verifier),
                failed_attempts: 0,
                locked: false,
                consumed: false,
            }),
            active: AtomicBool::new(true),
            failed_attempts: AtomicU32::new(0),
            idle_timeout_secs: idle_secs,
            created_at: now,
            max_lifetime: Duration::from_secs(idle_secs.saturating_mul(4).max(300)),
            last_activity: Mutex::new(now),
            destroy_reason: Mutex::new(None),
            destroy_tx,
        });

        let st_loop = Arc::clone(&state);
        let join = flx_core::spawn_boxed(async move {
            let conns = Arc::new(Mutex::new((0usize, HashMap::<IpAddr, usize>::new())));
            let mut ticker = tokio::time::interval(Duration::from_millis(200));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = destroy_rx.changed() => {
                        if *destroy_rx.borrow() { break; }
                    }
                    _ = ticker.tick() => {
                        let idle = st_loop.last_activity.lock().map(|t| t.elapsed()).unwrap_or_default();
                        if idle >= Duration::from_secs(st_loop.idle_timeout_secs)
                            || st_loop.created_at.elapsed() >= st_loop.max_lifetime
                        {
                            st_loop.trigger_destroy("idle_timeout");
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, peer)) = accepted else { break };
                        let allowed = conns.lock().map(|mut g| {
                            let cur = g.1.get(&peer.ip()).copied().unwrap_or(0);
                            if g.0 >= MAX_WEB_SHARE_CONNS || cur >= MAX_WEB_SHARE_CONNS_PER_IP {
                                false
                            } else {
                                g.0 += 1;
                                g.1.insert(peer.ip(), cur + 1);
                                true
                            }
                        }).unwrap_or(false);
                        if !allowed { drop(stream); continue; }
                        let st_conn = Arc::clone(&st_loop);
                        let c_arc = Arc::clone(&conns);
                        let conn_destroy = destroy_rx.clone();
                        flx_core::spawn_boxed(async move {
                            let _ = handle_http_conn(stream, st_conn, conn_destroy).await;
                            if let Ok(mut g) = c_arc.lock() {
                                g.0 = g.0.saturating_sub(1);
                                if let Some(v) = g.1.get_mut(&peer.ip()) {
                                    *v = v.saturating_sub(1);
                                    if *v == 0 { g.1.remove(&peer.ip()); }
                                }
                            }
                        });
                    }
                }
            }
            drop(listener);
            st_loop.trigger_destroy("stopped");
        });

        let created = WebShareCreated {
            session_id: session_id.clone(),
            mode,
            listen_addr,
            url: format!("http://{listen_addr}/"),
            rel_path: validated_rel,
            pin,
            pin_fingerprint_sha256: pin_fp,
            idle_timeout_secs: idle_secs,
            html_bytes: WEB_SHARE_HTML.len(),
            transport_security,
        };
        let handle = Self {
            session_id,
            port: listen_addr.port(),
            state,
            join: Some(join),
        };
        Ok((handle, created))
    }

    pub fn status_view(&self) -> WebShareStatusView {
        self.state.status_view()
    }

    pub fn is_active(&self) -> bool {
        self.state.active.load(Ordering::Acquire)
    }

    pub async fn stop(&mut self, reason: &str) {
        self.state.trigger_destroy(reason);
        if let Some(j) = self.join.take() {
            let _ = j.await;
        }
    }
}

#[cfg(test)]
mod p1_3_pin_order_tests {
    use super::*;

    #[tokio::test]
    async fn consumed_session_verifies_pin_before_reporting_already_consumed() {
        let dir = std::env::temp_dir().join(format!("flx-ws-p13-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("a.bin"), b"hello").unwrap();
        let (mut handle, created) = WebShareHandle::start(
            dir.clone(),
            WebShareMode::Download,
            Some("a.bin".into()),
            30,
            false,
        )
        .await
        .unwrap();
        assert!(matches!(
            handle.state.verify_and_consume_pin(&created.pin),
            PinCheckOutcome::Authorized
        ));
        // Wrong PIN while active && consumed MUST return Invalid (never AlreadyConsumed oracle)
        assert!(matches!(
            handle.state.verify_and_consume_pin("000000"),
            PinCheckOutcome::Invalid {
                attempts_remaining: 4
            }
        ));
        // Correct PIN while active && consumed returns AlreadyConsumed
        assert!(matches!(
            handle.state.verify_and_consume_pin(&created.pin),
            PinCheckOutcome::AlreadyConsumed
        ));
        handle.stop("done").await;
        let _ = fs::remove_dir_all(&dir);
    }
}
