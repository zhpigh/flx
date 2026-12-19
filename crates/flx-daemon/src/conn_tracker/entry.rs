//! Internal active entry, bounded history ring, and RAII [`LiveConnGuard`] for `ConnTracker`.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use flx_core::routing::flow_diag::non_zero_ms;
use flx_core::{ProxyConnGuard, VecMap};
use tokio::sync::watch;

use crate::handlers_wave8::now_unix_ms;

use super::ConnTracker;
use super::types::{ConnRecord, ConnState, MAX_HISTORY_CONNS};

#[inline]
fn load_opt_ms(atom: &AtomicU64) -> Option<u64> {
    non_zero_ms(Some(atom.load(Ordering::Relaxed)))
}

#[derive(Debug)]
pub(super) struct ActiveConnEntry {
    pub(super) seq: u64,
    pub(super) id: String,
    pub(super) network: String,
    pub(super) host: String,
    pub(super) port: u16,
    pub(super) rule_type: String,
    pub(super) rule_payload: String,
    pub(super) group: Option<String>,
    pub(super) outbound: String,
    pub(super) circle_id: Option<String>,
    pub(super) process_name: Option<String>,
    pub(super) app_name: Option<String>,
    pub(super) flow_status: Option<String>,
    pub(super) close_reason: Option<String>,
    pub(super) dns_ms: Option<u64>,
    pub(super) connect_ms: Option<u64>,
    pub(super) tls_ms: Option<u64>,
    pub(super) ttfb_ms: Arc<AtomicU64>,
    pub(super) rtt_ms: Arc<AtomicU64>,
    pub(super) upload_bytes: Arc<AtomicU64>,
    pub(super) download_bytes: Arc<AtomicU64>,
    pub(super) started_at_ms: u64,
    pub(super) closed_flag: Arc<AtomicBool>,
    pub(super) cancel_tx: watch::Sender<bool>,
}

impl ActiveConnEntry {
    pub(super) fn snapshot_active(&self, now_ms: u64) -> ConnRecord {
        ConnRecord {
            id: self.id.clone(),
            network: self.network.clone(),
            host: self.host.clone(),
            port: self.port,
            rule_type: self.rule_type.clone(),
            rule_payload: self.rule_payload.clone(),
            group: self.group.clone(),
            outbound: self.outbound.clone(),
            circle_id: self.circle_id.clone(),
            state: ConnState::Active,
            upload_bytes: self.upload_bytes.load(Ordering::Relaxed),
            download_bytes: self.download_bytes.load(Ordering::Relaxed),
            started_at_ms: self.started_at_ms,
            closed_at_ms: None,
            duration_ms: now_ms.saturating_sub(self.started_at_ms),
            process_name: self.process_name.clone(),
            app_name: self.app_name.clone(),
            flow_status: self.flow_status.clone(),
            close_reason: self.close_reason.clone(),
            dns_ms: non_zero_ms(self.dns_ms),
            connect_ms: non_zero_ms(self.connect_ms),
            tls_ms: non_zero_ms(self.tls_ms),
            ttfb_ms: load_opt_ms(&self.ttfb_ms),
            rtt_ms: load_opt_ms(&self.rtt_ms),
        }
    }

    pub(super) fn into_closed(self, now_ms: u64) -> (u64, ConnRecord) {
        let _ = self.cancel_tx.send(true);
        let closed_at = now_ms.max(self.started_at_ms);
        let rec = ConnRecord {
            id: self.id,
            network: self.network,
            host: self.host,
            port: self.port,
            rule_type: self.rule_type,
            rule_payload: self.rule_payload,
            group: self.group,
            outbound: self.outbound,
            circle_id: self.circle_id,
            state: ConnState::Closed,
            upload_bytes: self.upload_bytes.load(Ordering::Relaxed),
            download_bytes: self.download_bytes.load(Ordering::Relaxed),
            started_at_ms: self.started_at_ms,
            closed_at_ms: Some(closed_at),
            duration_ms: closed_at.saturating_sub(self.started_at_ms),
            process_name: self.process_name,
            app_name: self.app_name,
            flow_status: self.flow_status,
            close_reason: self.close_reason,
            dns_ms: non_zero_ms(self.dns_ms),
            connect_ms: non_zero_ms(self.connect_ms),
            tls_ms: non_zero_ms(self.tls_ms),
            ttfb_ms: load_opt_ms(&self.ttfb_ms),
            rtt_ms: load_opt_ms(&self.rtt_ms),
        };
        (self.seq, rec)
    }
}

#[derive(Debug)]
pub(super) struct TrackerState {
    pub(super) next_seq: u64,
    pub(super) total_opened: u64,
    pub(super) total_closed: u64,
    pub(super) active: VecMap<String, ActiveConnEntry>,
    pub(super) history: VecDeque<(u64, ConnRecord)>,
}

impl TrackerState {
    pub(super) fn new(max_history: usize) -> Self {
        Self {
            next_seq: 0,
            total_opened: 0,
            total_closed: 0,
            active: VecMap::new(),
            history: VecDeque::with_capacity(max_history.min(MAX_HISTORY_CONNS)),
        }
    }

    pub(super) fn push_history(&mut self, seq: u64, rec: ConnRecord, max_history: usize) {
        if max_history == 0 {
            return;
        }
        while self.history.len() >= max_history {
            self.history.pop_front();
        }
        self.history.push_back((seq, rec));
    }
}

/// RAII handle for a live tracked connection. Dropping it finalizes the entry into history.
#[derive(Debug)]
pub struct LiveConnGuard {
    pub(super) id: String,
    pub(super) tracker: ConnTracker,
    pub(super) started_instant: Instant,
    pub(super) ttfb_ms: Arc<AtomicU64>,
    pub(super) rtt_ms: Arc<AtomicU64>,
    pub(super) upload_bytes: Arc<AtomicU64>,
    pub(super) download_bytes: Arc<AtomicU64>,
    pub(super) total_upload_bytes: Arc<AtomicU64>,
    pub(super) total_download_bytes: Arc<AtomicU64>,
    pub(super) closed_flag: Arc<AtomicBool>,
    pub(super) cancel_rx: watch::Receiver<bool>,
}

impl LiveConnGuard {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn add_bytes(&self, upload: u64, download: u64) {
        if upload > 0 {
            self.upload_bytes.fetch_add(upload, Ordering::Relaxed);
            self.total_upload_bytes.fetch_add(upload, Ordering::Relaxed);
        }
        if download > 0 {
            if self.ttfb_ms.load(Ordering::Relaxed) == 0 {
                let elapsed = (self.started_instant.elapsed().as_millis() as u64).max(1);
                let _ =
                    self.ttfb_ms
                        .compare_exchange(0, elapsed, Ordering::AcqRel, Ordering::Relaxed);
            }
            self.download_bytes.fetch_add(download, Ordering::Relaxed);
            self.total_download_bytes
                .fetch_add(download, Ordering::Relaxed);
        }
    }

    pub fn record_rtt_ms(&self, ms: u64) {
        if ms > 0 {
            self.rtt_ms.store(ms, Ordering::Relaxed);
        }
    }

    pub fn cancel_rx(&self) -> watch::Receiver<bool> {
        self.cancel_rx.clone()
    }

    pub fn is_cancelled(&self) -> bool {
        *self.cancel_rx.borrow()
    }
}

impl Drop for LiveConnGuard {
    fn drop(&mut self) {
        if self.closed_flag.load(Ordering::Acquire) {
            return;
        }
        self.tracker.finalize_dropped(&self.id, now_unix_ms());
    }
}

impl ProxyConnGuard for LiveConnGuard {
    fn add_bytes(&self, upload: u64, download: u64) {
        LiveConnGuard::add_bytes(self, upload, download);
    }

    fn cancel_rx(&self) -> watch::Receiver<bool> {
        LiveConnGuard::cancel_rx(self)
    }
}
