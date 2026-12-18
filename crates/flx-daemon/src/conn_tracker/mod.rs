//! Wave 60 bounded live connection & rule-hit tracker with real cancellation tokens.
//!
//! Tracks active forwarded streams (transparent tunnels, isolated proxies, mixed inbound)
//! with lock-free atomic byte counters, bounded active capacity (`MAX_ACTIVE_CONNS = 512`),
//! bounded closed history ring (`MAX_HISTORY_CONNS = 1024`), and real `watch::Sender<bool>`
//! cancellation tokens so `conn.close`, `conn.close_all`, and `network.roam` genuinely abort
//! live streams instead of merely deleting map entries.

mod entry;
pub(crate) mod rpc_parse;
mod selective;
pub mod types;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use flx_core::{GuardrailError, ProxyConnGuard, ProxyConnHook, ProxyConnMeta};
use tokio::sync::watch;

use crate::handlers_wave8::now_unix_ms;
pub use entry::LiveConnGuard;
use entry::{ActiveConnEntry, TrackerState};
pub use types::{
    ConnListFilter, ConnListPage, ConnOpenSpec, ConnRecord, ConnState, ConnStateFilter,
    ConnStatsSnapshot, DEFAULT_CONN_LIST_LIMIT, MAX_ACTIVE_CONNS, MAX_CONN_HOST_LEN,
    MAX_CONN_LIST_LIMIT, MAX_CONN_META_LEN, MAX_HISTORY_CONNS, OutboundConnStats,
    sanitize_conn_host_lossy, validate_conn_host,
};
use types::{sanitize_meta_field, validate_network};

#[derive(Debug)]
struct ConnTrackerInner {
    max_active: usize,
    max_history: usize,
    total_upload_bytes: Arc<AtomicU64>,
    total_download_bytes: Arc<AtomicU64>,
    state: Mutex<TrackerState>,
}

/// Thread-safe, bounded live connection & rule-hit tracker with real cancellation support.
#[derive(Debug, Clone)]
pub struct ConnTracker {
    inner: Arc<ConnTrackerInner>,
}

impl Default for ConnTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ConnTracker {
    pub fn new() -> Self {
        Self::with_limits(MAX_ACTIVE_CONNS, MAX_HISTORY_CONNS)
    }

    pub fn with_limits(max_active: usize, max_history: usize) -> Self {
        let cap_active = max_active.clamp(1, MAX_ACTIVE_CONNS);
        let cap_history = max_history.min(MAX_HISTORY_CONNS);
        Self {
            inner: Arc::new(ConnTrackerInner {
                max_active: cap_active,
                max_history: cap_history,
                total_upload_bytes: Arc::new(AtomicU64::new(0)),
                total_download_bytes: Arc::new(AtomicU64::new(0)),
                state: Mutex::new(TrackerState::new(cap_history)),
            }),
        }
    }

    /// Register a new active connection, returning a RAII [`LiveConnGuard`] holding the live
    /// cancellation receiver and lock-free byte counters.
    pub fn try_register(&self, spec: ConnOpenSpec) -> Result<LiveConnGuard, GuardrailError> {
        let network = validate_network(&spec.network)?;
        let host = validate_conn_host(&spec.host)?;
        let rule_type = sanitize_meta_field(&spec.rule_type, "FINAL");
        let rule_payload = sanitize_meta_field(&spec.rule_payload, "");
        let outbound = sanitize_meta_field(&spec.outbound, "direct");
        let group = spec
            .group
            .map(|g| sanitize_meta_field(&g, ""))
            .filter(|g| !g.is_empty());
        let circle_id = spec
            .circle_id
            .map(|c| sanitize_meta_field(&c, ""))
            .filter(|c| !c.is_empty());

        let (cancel_tx, cancel_rx) = watch::channel(false);
        let upload_bytes = Arc::new(AtomicU64::new(0));
        let download_bytes = Arc::new(AtomicU64::new(0));
        let closed_flag = Arc::new(AtomicBool::new(false));
        let started_at_ms = now_unix_ms();

        let id = {
            let mut st = self
                .inner
                .state
                .lock()
                .map_err(|_| GuardrailError::conflict("conn tracker lock poisoned"))?;
            if st.active.len() >= self.inner.max_active {
                return Err(GuardrailError::conflict(&format!(
                    "maximum active connections ({}) reached",
                    self.inner.max_active
                )));
            }
            st.next_seq = st.next_seq.saturating_add(1);
            st.total_opened = st.total_opened.saturating_add(1);
            let seq = st.next_seq;
            let id = format!("conn-{seq}");
            st.active.insert(
                id.clone(),
                ActiveConnEntry {
                    seq,
                    id: id.clone(),
                    network,
                    host,
                    port: spec.port,
                    rule_type,
                    rule_payload,
                    group,
                    outbound,
                    circle_id,
                    upload_bytes: Arc::clone(&upload_bytes),
                    download_bytes: Arc::clone(&download_bytes),
                    started_at_ms,
                    closed_flag: Arc::clone(&closed_flag),
                    cancel_tx,
                },
            );
            id
        };

        Ok(LiveConnGuard {
            id,
            tracker: self.clone(),
            upload_bytes,
            download_bytes,
            total_upload_bytes: Arc::clone(&self.inner.total_upload_bytes),
            total_download_bytes: Arc::clone(&self.inner.total_download_bytes),
            closed_flag,
            cancel_rx,
        })
    }

    pub(super) fn finalize_dropped(&self, id: &str, now_ms: u64) {
        if let Ok(mut st) = self.inner.state.lock()
            && let Some(entry) = st.active.remove(id)
        {
            entry.closed_flag.store(true, Ordering::Release);
            let (seq, rec) = entry.into_closed(now_ms);
            st.total_closed = st.total_closed.saturating_add(1);
            st.push_history(seq, rec, self.inner.max_history);
        }
    }

    /// Close a single active connection by ID, firing its real cancellation token and moving it
    /// into bounded closed history. Returns `true` if an active connection was matched.
    pub fn close(&self, id: &str) -> bool {
        let Ok(mut st) = self.inner.state.lock() else {
            return false;
        };
        let Some(entry) = st.active.remove(id) else {
            return false;
        };
        entry.closed_flag.store(true, Ordering::Release);
        let (seq, rec) = entry.into_closed(now_unix_ms());
        st.total_closed = st.total_closed.saturating_add(1);
        st.push_history(seq, rec, self.inner.max_history);
        true
    }

    /// Close all active connections matching optional `outbound`, `circle_id`, and `rule_type`.
    pub fn close_matching(
        &self,
        outbound: Option<&str>,
        circle_id: Option<&str>,
        rule_type: Option<&str>,
    ) -> Vec<String> {
        let Ok(mut st) = self.inner.state.lock() else {
            return Vec::new();
        };
        let matched_ids: Vec<String> = st
            .active
            .values()
            .filter(|e| {
                outbound.is_none_or(|o| e.outbound == o)
                    && circle_id.is_none_or(|c| e.circle_id.as_deref() == Some(c))
                    && rule_type.is_none_or(|r| e.rule_type.eq_ignore_ascii_case(r))
            })
            .map(|e| e.id.clone())
            .collect();
        let now_ms = now_unix_ms();
        let mut closed = Vec::with_capacity(matched_ids.len());
        for id in matched_ids {
            if let Some(entry) = st.active.remove(&id) {
                entry.closed_flag.store(true, Ordering::Release);
                let (seq, rec) = entry.into_closed(now_ms);
                st.total_closed = st.total_closed.saturating_add(1);
                st.push_history(seq, rec, self.inner.max_history);
                closed.push(id);
            }
        }
        closed
    }

    /// Close every currently active connection (used during daemon shutdown).
    pub fn close_all(&self) -> usize {
        self.close_matching(None, None, None).len()
    }

    /// Query active and/or closed connections with filtering and bounded pagination (newest first).
    pub fn list(&self, filter: &ConnListFilter) -> ConnListPage {
        let Ok(st) = self.inner.state.lock() else {
            return ConnListPage {
                state: filter.state,
                connections: Vec::new(),
                total_matched: 0,
                active_count: 0,
                closed_history_count: 0,
            };
        };
        let now_ms = now_unix_ms();
        let query_lc = filter.query.as_ref().map(|q| q.to_ascii_lowercase());
        let matches_record = |r: &ConnRecord| -> bool {
            filter.outbound.as_deref().is_none_or(|o| r.outbound == o)
                && filter
                    .circle_id
                    .as_deref()
                    .is_none_or(|c| r.circle_id.as_deref() == Some(c))
                && filter
                    .rule_type
                    .as_deref()
                    .is_none_or(|rt| r.rule_type.eq_ignore_ascii_case(rt))
                && query_lc
                    .as_deref()
                    .is_none_or(|q| r.host.to_ascii_lowercase().contains(q))
        };

        let mut rows: Vec<(u64, ConnRecord)> = Vec::new();
        if matches!(filter.state, ConnStateFilter::Active | ConnStateFilter::All) {
            for e in st.active.values() {
                let rec = e.snapshot_active(now_ms);
                if matches_record(&rec) {
                    rows.push((e.seq, rec));
                }
            }
        }
        if matches!(filter.state, ConnStateFilter::Closed | ConnStateFilter::All) {
            for (seq, rec) in &st.history {
                if matches_record(rec) {
                    rows.push((*seq, rec.clone()));
                }
            }
        }
        flx_core::compact_sort_by(&mut rows, |a, b| b.0.cmp(&a.0));
        let total_matched = rows.len();
        let limit = filter.limit.clamp(1, MAX_CONN_LIST_LIMIT);
        let connections = rows.into_iter().take(limit).map(|(_, r)| r).collect();
        ConnListPage {
            state: filter.state,
            connections,
            total_matched,
            active_count: st.active.len(),
            closed_history_count: st.history.len(),
        }
    }

    /// Snapshot live & cumulative statistics plus per-outbound aggregates.
    pub fn stats(&self) -> ConnStatsSnapshot {
        let Ok(st) = self.inner.state.lock() else {
            return ConnStatsSnapshot {
                active_count: 0,
                closed_history_count: 0,
                max_active_conns: self.inner.max_active,
                max_history_conns: self.inner.max_history,
                total_opened: 0,
                total_closed: 0,
                total_upload_bytes: 0,
                total_download_bytes: 0,
                by_outbound: BTreeMap::new(),
            };
        };
        let mut by_outbound: BTreeMap<String, OutboundConnStats> = BTreeMap::new();
        for e in st.active.values() {
            let agg = by_outbound.entry(e.outbound.clone()).or_default();
            agg.active_count += 1;
            agg.total_count += 1;
            agg.upload_bytes = agg
                .upload_bytes
                .saturating_add(e.upload_bytes.load(Ordering::Relaxed));
            agg.download_bytes = agg
                .download_bytes
                .saturating_add(e.download_bytes.load(Ordering::Relaxed));
        }
        for (_, rec) in &st.history {
            let agg = by_outbound.entry(rec.outbound.clone()).or_default();
            agg.closed_count += 1;
            agg.total_count += 1;
            agg.upload_bytes = agg.upload_bytes.saturating_add(rec.upload_bytes);
            agg.download_bytes = agg.download_bytes.saturating_add(rec.download_bytes);
        }
        ConnStatsSnapshot {
            active_count: st.active.len(),
            closed_history_count: st.history.len(),
            max_active_conns: self.inner.max_active,
            max_history_conns: self.inner.max_history,
            total_opened: st.total_opened,
            total_closed: st.total_closed,
            total_upload_bytes: self.inner.total_upload_bytes.load(Ordering::Relaxed),
            total_download_bytes: self.inner.total_download_bytes.load(Ordering::Relaxed),
            by_outbound,
        }
    }
}

impl ProxyConnHook for ConnTracker {
    fn on_open(&self, meta: ProxyConnMeta) -> Option<Box<dyn ProxyConnGuard>> {
        let host = sanitize_conn_host_lossy(&meta.host);
        if host.is_empty() {
            return None;
        }
        self.try_register(ConnOpenSpec {
            network: meta.network,
            host,
            port: meta.port,
            rule_type: meta.rule_type,
            rule_payload: meta.rule_payload,
            group: meta.group,
            outbound: meta.outbound,
            circle_id: meta.circle_id,
        })
        .ok()
        .map(|g| Box::new(g) as Box<dyn ProxyConnGuard>)
    }
}
