//! Daemon runtime state for `sovereign.feedback.v1` crash notices, local friction ring, and bundles.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use flx_core::feedback::{
    FeedbackPreview, RsiFeedbackEntry, RsiFeedbackQueue, ensure_confined_dir_0700,
    generate_feedback_id, resolve_private_feedback_dir, to_sovereign_feedback_preview,
};
use flx_core::{
    CrashNoticeStore, DEFAULT_FRICTION_RING_CAPACITY, FeedbackEndpoints, FeedbackError,
    FeedbackSanitizer, FrictionRing,
};

use crate::runtime::DaemonRuntime;

const BENIGN_RUNTIME_VALUES: &[&str] = &[
    "true",
    "false",
    "tls",
    "ws",
    "wss",
    "grpc",
    "h2",
    "http",
    "http/1.1",
    "tcp",
    "udp",
    "quic",
    "none",
    "auto",
    "direct",
    "reject",
    "rule",
    "global",
    "chrome",
    "firefox",
    "safari",
    "ios",
    "android",
    "random",
    "randomized",
    "clash",
    "v2ray",
    "meta",
    "singbox",
    "local",
    "system",
    "dark",
    "light",
    "omitted",
    "xtls-rprx-vision",
    "aes-128-gcm",
    "aes-256-gcm",
    "chacha20-poly1305",
    "2022-blake3-aes-128-gcm",
    "2022-blake3-aes-256-gcm",
    "localhost",
    "127.0.0.1",
    "subscribe",
    "subscription",
    "download",
    "client",
    "config",
    "profile",
];

/// Shared Wave 30A feedback runtime attached to `DaemonRuntime`.
#[derive(Debug)]
pub struct FeedbackRuntime {
    pub crash_store: Mutex<CrashNoticeStore>,
    pub friction_ring: Mutex<FrictionRing>,
    pub rsi_queue: Mutex<Option<RsiFeedbackQueue>>,
    pub base_dir: Mutex<PathBuf>,
    pub bundle_dir: Mutex<PathBuf>,
    pub endpoints: Mutex<FeedbackEndpoints>,
    allow_loopback_relay: AtomicBool,
}

impl Default for FeedbackRuntime {
    fn default() -> Self {
        let base = default_private_runtime_dir();
        Self {
            crash_store: Mutex::new(CrashNoticeStore::new(
                base.join("pending-crash-notice.json"),
            )),
            friction_ring: Mutex::new(FrictionRing::new(DEFAULT_FRICTION_RING_CAPACITY, None)),
            rsi_queue: Mutex::new(RsiFeedbackQueue::open_default("flx").ok()),
            bundle_dir: Mutex::new(base.join("bundles")),
            base_dir: Mutex::new(base),
            endpoints: Mutex::new(FeedbackEndpoints::default()),
            allow_loopback_relay: AtomicBool::new(false),
        }
    }
}

impl FeedbackRuntime {
    /// Configure persistent state directory for crash notices, local friction ring, and bundles.
    pub fn configure_base_dir(&self, base_dir: &Path) {
        let fb_dir = base_dir.join("feedback");
        if let Ok(mut root) = self.base_dir.lock() {
            *root = fb_dir.clone();
        }
        if let Ok(mut cs) = self.crash_store.lock() {
            *cs = CrashNoticeStore::new(fb_dir.join("pending-crash-notice.json"));
        }
        if let Ok(mut ring) = self.friction_ring.lock() {
            ring.set_persist_path(Some(fb_dir.join("feedback-friction-ring.jsonl")));
            let _ = ring.load_from_disk();
        }
        if let Ok(mut bdir) = self.bundle_dir.lock() {
            *bdir = fb_dir.join("bundles");
        }
        if let Ok(mut rq) = self.rsi_queue.lock() {
            *rq = RsiFeedbackQueue::in_root("flx", base_dir.to_path_buf()).ok();
        }
    }

    /// Re-root the isolated `sovereign.rsi.v1` local queue under `<sovereign_root>/apps/flx/feedback-queue.jsonl`.
    pub fn configure_sovereign_root(&self, sovereign_root: PathBuf) {
        if let Ok(mut rq) = self.rsi_queue.lock() {
            *rq = RsiFeedbackQueue::in_root("flx", sovereign_root).ok();
        }
    }

    /// Record a sanitized local-only `sovereign.rsi.v1` friction summary (0600, 0 network).
    pub fn record_rsi_summary(
        &self,
        preview: &FeedbackPreview,
        channel_label: &str,
    ) -> Option<RsiFeedbackEntry> {
        let sov_preview = to_sovereign_feedback_preview(preview).ok()?;
        let guard = self.rsi_queue.lock().ok()?;
        let queue = guard.as_ref()?;
        queue.record_local_summary(&sov_preview, channel_label).ok()
    }

    /// Read all sanitized local `sovereign.rsi.v1` entries for `flx` (strictly read-only).
    pub fn list_rsi_entries(&self) -> Vec<RsiFeedbackEntry> {
        self.rsi_queue
            .lock()
            .ok()
            .and_then(|g| g.as_ref().and_then(|q| q.list_entries().ok()))
            .unwrap_or_default()
    }

    /// Test-only helper enabling loopback HTTP relay endpoints for zero-mock local listener tests.
    pub fn set_allow_loopback_relay_for_test(&self, allow: bool) {
        self.allow_loopback_relay.store(allow, Ordering::Relaxed);
    }

    /// Test-only helper binding a controlled loopback relay URL for zero-mock local listener tests.
    pub fn set_loopback_relay_for_test(&self, url: impl Into<String>) {
        self.allow_loopback_relay.store(true, Ordering::Relaxed);
        if let Ok(mut ep) = self.endpoints.lock() {
            ep.anonymous_relay_url = url.into();
        }
    }

    pub fn allow_loopback_relay(&self) -> bool {
        self.allow_loopback_relay.load(Ordering::Relaxed)
    }

    pub fn current_endpoints(&self) -> FeedbackEndpoints {
        self.endpoints.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Return and validate the symlink-free `0700` managed bundle directory confined under `base_dir`.
    pub fn confined_bundle_dir(&self) -> Result<PathBuf, FeedbackError> {
        let root = self
            .base_dir
            .lock()
            .map_err(|_| FeedbackError::InvalidConfig("feedback base_dir lock poisoned".into()))?
            .clone();
        let target = self
            .bundle_dir
            .lock()
            .map_err(|_| FeedbackError::InvalidConfig("feedback bundle_dir lock poisoned".into()))?
            .clone();
        ensure_confined_dir_0700(&root, &target)
    }
}

fn default_private_runtime_dir() -> PathBuf {
    let suffix = generate_feedback_id("rt");
    if let Ok(private_dir) = resolve_private_feedback_dir(&suffix) {
        return private_dir;
    }
    // Only when HOME/XDG_STATE_HOME are absent (e.g. minimal sandbox), use CSPRNG unpredictable dir.
    let rand_a = generate_feedback_id("flx");
    let rand_b = generate_feedback_id("fb");
    std::env::temp_dir().join(format!("{rand_a}-{rand_b}"))
}

/// Build a `FeedbackSanitizer` preloaded with live proxy node server hosts, `credential_ref`,
/// sensitive `transport_options`, subscription URLs, hosts, and query/path tokens so nothing leaks.
pub(crate) async fn build_runtime_sanitizer(rt: &DaemonRuntime) -> FeedbackSanitizer {
    let mut terms = Vec::new();
    for node in rt.cp.list_nodes().await {
        push_if_sensitive(&mut terms, node.server.trim().trim_end_matches('.'));
        if let Some(ref cred) = node.credential_ref {
            let trimmed = cred.trim();
            push_if_sensitive(&mut terms, trimmed);
            if trimmed.contains(':') {
                for part in trimmed.split(':') {
                    push_if_sensitive(&mut terms, part.trim());
                }
            }
        }
        for val in node.transport_options.values() {
            push_if_sensitive(&mut terms, val.trim());
        }
    }
    for sub in rt.subscriptions.read().await.iter() {
        let url = sub.fetch_url().trim();
        if !url.is_empty() {
            terms.push(url.to_string());
            extract_subscription_secret_tokens(url, &mut terms);
        }
        push_if_sensitive(&mut terms, sub.url_host.trim().trim_end_matches('.'));
    }
    FeedbackSanitizer::new(terms)
}

fn push_if_sensitive(terms: &mut Vec<String>, raw: &str) {
    let s = raw.trim();
    if s.len() < 4 {
        return;
    }
    let lower = s.to_ascii_lowercase();
    if BENIGN_RUNTIME_VALUES.contains(&lower.as_str()) {
        return;
    }
    terms.push(s.to_string());
}

fn extract_subscription_secret_tokens(url: &str, terms: &mut Vec<String>) {
    let no_frag = url.split('#').next().unwrap_or(url);
    if let Some((path_part, query)) = no_frag.split_once('?') {
        for pair in query.split('&') {
            let val = pair.split_once('=').map_or(pair, |(_, v)| v).trim();
            push_if_sensitive(terms, val);
            let decoded = percent_decode_simple(val);
            if decoded != val {
                push_if_sensitive(terms, &decoded);
            }
        }
        collect_opaque_path_tokens(path_part, terms);
    } else {
        collect_opaque_path_tokens(no_frag, terms);
    }
}

fn collect_opaque_path_tokens(url_without_query: &str, terms: &mut Vec<String>) {
    let Some((_, after_scheme)) = url_without_query.split_once("://") else {
        return;
    };
    let Some((_, path)) = after_scheme.split_once('/') else {
        return;
    };
    for seg in path.split('/') {
        let s = seg.trim();
        let has_digit = s.bytes().any(|b| b.is_ascii_digit());
        let has_alpha = s.bytes().any(|b| b.is_ascii_alphabetic());
        if s.len() >= 12 || (s.len() >= 8 && has_digit && has_alpha) {
            push_if_sensitive(terms, s);
        }
    }
}

fn percent_decode_simple(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
            && val.is_ascii()
            && val >= 0x20
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}
