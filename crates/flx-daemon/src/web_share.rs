//! On-demand self-destructing `< 15 KB` zero-dependency one-time PIN Web Share server.
//!
//! Security invariants:
//! - Disabled by default; started ONLY via Human-only `transfer.web_share` RPC on dynamic port `0`.
//! - Plaintext 6-digit PIN is returned ONCE to the caller and immediately zeroized; server RAM
//!   keeps ONLY a domain-separated SHA-256 verifier checked with `constant_time_eq` (L-013/L-014).
//! - Circuit-breaker locks out and self-destructs after 5 wrong PIN attempts.
//! - Automatically destroys listening socket & zeroizes verifier after 1 transfer or idle timeout (60s).
//! - RSI #10: strictly confined to `sandbox_root` via `resolve_confined_path` + `O_NOFOLLOW` (no bare `local_path`).

use std::collections::HashMap;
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
use crate::web_share_ui::{
    MAX_WEB_SHARE_HTML_BYTES, WEB_SHARE_HTML, derive_pin_fingerprint, derive_pin_verifier,
    generate_session_id, generate_six_digit_pin,
};

pub const DEFAULT_WEB_SHARE_IDLE_SECS: u64 = 60;
pub const MAX_WEB_SHARE_IDLE_SECS: u64 = 300;
pub const MAX_WEB_SHARE_PIN_ATTEMPTS: u32 = 5;
pub const MAX_WEB_SHARE_CONNS: usize = 8;
pub const MAX_WEB_SHARE_CONNS_PER_IP: usize = 4;

/// Operating mode of a one-time Web Share session (`Serialize`-only, RSI #06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WebShareMode {
    Download,
    Upload,
}

impl WebShareMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Download => "download",
            Self::Upload => "upload",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "download" => Some(Self::Download),
            "upload" => Some(Self::Upload),
            _ => None,
        }
    }
}

/// Sanitized read-only Web Share status projection (`Serialize`-only, NEVER carries plaintext PIN).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WebShareStatusView {
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<WebShareMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listen_addr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rel_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin_fingerprint_sha256: Option<String>,
    pub failed_pin_attempts: u32,
    pub max_pin_attempts: u32,
    pub idle_timeout_secs: u64,
    pub html_bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destroy_reason: Option<String>,
}

impl Default for WebShareStatusView {
    fn default() -> Self {
        Self {
            active: false,
            session_id: None,
            mode: None,
            listen_addr: None,
            port: None,
            rel_path: None,
            pin_fingerprint_sha256: None,
            failed_pin_attempts: 0,
            max_pin_attempts: MAX_WEB_SHARE_PIN_ATTEMPTS,
            idle_timeout_secs: DEFAULT_WEB_SHARE_IDLE_SECS,
            html_bytes: WEB_SHARE_HTML.len(),
            destroy_reason: None,
        }
    }
}

/// Ephemeral one-time creation receipt returned ONLY once to the Human RPC caller (RSI #10).
#[derive(Debug)]
pub struct WebShareCreated {
    pub session_id: String,
    pub mode: WebShareMode,
    pub listen_addr: SocketAddr,
    pub url: String,
    pub rel_path: Option<String>,
    pub pin: Zeroizing<String>,
    pub pin_fingerprint_sha256: String,
    pub idle_timeout_secs: u64,
    pub html_bytes: usize,
}

#[derive(Debug)]
pub(crate) struct WebShareState {
    pub session_id: String,
    pub mode: WebShareMode,
    pub sandbox_root: PathBuf,
    pub download_rel_path: Option<String>,
    pub listen_addr: SocketAddr,
    pub pin_fingerprint_sha256: String,
    pin_verifier: Mutex<Zeroizing<[u8; 32]>>,
    pub active: AtomicBool,
    pub completed: AtomicBool,
    pub failed_attempts: AtomicU32,
    pub idle_timeout_secs: u64,
    pub last_activity: Mutex<Instant>,
    pub destroy_reason: Mutex<Option<String>>,
    destroy_tx: watch::Sender<bool>,
}

impl WebShareState {
    pub(crate) fn verify_pin_ct(&self, candidate: &str) -> Result<(), u32> {
        if !self.active.load(Ordering::Acquire) {
            return Err(0);
        }
        let cand_hash = derive_pin_verifier(&self.session_id, candidate);
        let matched = self
            .pin_verifier
            .lock()
            .map(|g| constant_time_eq(&cand_hash, &g[..]))
            .unwrap_or(false);
        if matched {
            Ok(())
        } else {
            let fails = self.failed_attempts.fetch_add(1, Ordering::AcqRel) + 1;
            let remaining = MAX_WEB_SHARE_PIN_ATTEMPTS.saturating_sub(fails);
            if fails >= MAX_WEB_SHARE_PIN_ATTEMPTS {
                self.trigger_destroy("pin_lockout");
            }
            Err(remaining)
        }
    }

    pub(crate) fn trigger_destroy(&self, reason: &str) {
        self.active.store(false, Ordering::Release);
        if let Ok(mut v) = self.pin_verifier.lock() {
            v.fill(0);
        }
        if let Ok(mut r) = self.destroy_reason.lock()
            && r.is_none()
        {
            *r = Some(reason.to_string());
        }
        let _ = self.destroy_tx.send(true);
    }

    pub(crate) fn touch(&self) {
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

        let bind_ip = if bind_lan {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        };
        let listener = TcpListener::bind(SocketAddr::new(bind_ip, 0)).await?;
        let listen_addr = listener.local_addr()?;
        let (destroy_tx, mut destroy_rx) = watch::channel(false);

        let state = Arc::new(WebShareState {
            session_id: session_id.clone(),
            mode,
            sandbox_root,
            download_rel_path: validated_rel.clone(),
            listen_addr,
            pin_fingerprint_sha256: pin_fp.clone(),
            pin_verifier: Mutex::new(Zeroizing::new(verifier)),
            active: AtomicBool::new(true),
            completed: AtomicBool::new(false),
            failed_attempts: AtomicU32::new(0),
            idle_timeout_secs: idle_secs,
            last_activity: Mutex::new(Instant::now()),
            destroy_reason: Mutex::new(None),
            destroy_tx,
        });

        let st_loop = Arc::clone(&state);
        let join = tokio::spawn(async move {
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
                        if idle >= Duration::from_secs(st_loop.idle_timeout_secs) {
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
                        tokio::spawn(async move {
                            let _ = handle_http_conn(stream, st_conn).await;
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
