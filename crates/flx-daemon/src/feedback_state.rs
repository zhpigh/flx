//! Daemon runtime state for `sovereign.feedback.v1` crash notices, local friction ring, and bundles.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use flx_core::{
    CrashNoticeStore, DEFAULT_FRICTION_RING_CAPACITY, FeedbackEndpoints, FeedbackSanitizer,
    FrictionRing,
};

use crate::runtime::DaemonRuntime;

static FALLBACK_FEEDBACK_SEQ: AtomicU64 = AtomicU64::new(1);

/// Shared Wave 30A feedback runtime attached to `DaemonRuntime`.
#[derive(Debug)]
pub struct FeedbackRuntime {
    pub crash_store: Mutex<CrashNoticeStore>,
    pub friction_ring: Mutex<FrictionRing>,
    pub bundle_dir: Mutex<PathBuf>,
    pub endpoints: Mutex<FeedbackEndpoints>,
    allow_loopback_relay: AtomicBool,
}

impl Default for FeedbackRuntime {
    fn default() -> Self {
        let seq = FALLBACK_FEEDBACK_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let base = std::env::temp_dir().join(format!("flx-feedback-{pid}-{seq}"));
        Self {
            crash_store: Mutex::new(CrashNoticeStore::new(
                base.join("pending-crash-notice.json"),
            )),
            friction_ring: Mutex::new(FrictionRing::new(DEFAULT_FRICTION_RING_CAPACITY, None)),
            bundle_dir: Mutex::new(base.join("bundles")),
            endpoints: Mutex::new(FeedbackEndpoints::default()),
            allow_loopback_relay: AtomicBool::new(false),
        }
    }
}

impl FeedbackRuntime {
    /// Configure persistent state directory for crash notices, local friction ring, and bundles.
    pub fn configure_base_dir(&self, base_dir: &Path) {
        let fb_dir = base_dir.join("feedback");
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
    }

    /// Test-only helper enabling loopback HTTP relay endpoints for zero-mock local listener tests.
    pub fn set_allow_loopback_relay_for_test(&self, allow: bool) {
        self.allow_loopback_relay.store(allow, Ordering::Relaxed);
    }

    pub fn allow_loopback_relay(&self) -> bool {
        self.allow_loopback_relay.load(Ordering::Relaxed)
    }

    pub fn current_endpoints(&self) -> FeedbackEndpoints {
        self.endpoints.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn current_bundle_dir(&self) -> PathBuf {
        self.bundle_dir
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| std::env::temp_dir().join("flx-feedback-bundles"))
    }
}

/// Build a `FeedbackSanitizer` preloaded with live proxy node server hosts and subscription URLs
/// from `DaemonRuntime` so no node endpoint or subscription URL can ever leak.
pub(crate) async fn build_runtime_sanitizer(rt: &DaemonRuntime) -> FeedbackSanitizer {
    let mut terms = Vec::new();
    for node in rt.cp.list_nodes().await {
        let srv = node.server.trim();
        if !srv.is_empty() && srv != "127.0.0.1" && srv != "localhost" {
            terms.push(srv.to_string());
        }
        for key in ["sni", "host", "server_name"] {
            if let Some(val) = node.transport_options.get(key) {
                let s = val.trim();
                if !s.is_empty() {
                    terms.push(s.to_string());
                }
            }
        }
    }
    for sub in rt.subscriptions.read().await.iter() {
        let url = sub.fetch_url().trim();
        if !url.is_empty() {
            terms.push(url.to_string());
        }
        let host = sub.url_host.trim();
        if !host.is_empty() && host != "localhost" && host != "127.0.0.1" {
            terms.push(host.to_string());
        }
    }
    FeedbackSanitizer::new(terms)
}
