use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{
    ActiveConnection, RouteQuery, RoutingEngine, RoutingMode, compute_invalidated_connections,
};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

/// Public telemetry descriptor for an active connection tracked by `flx-capture`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedConnInfo {
    pub conn_id: String,
    pub query: RouteQuery,
    pub selected_outbound: String,
    pub started_at_ms: u64,
}

/// Summary produced when routing state changes trigger selective connection invalidation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvalidationReport {
    pub total_active: usize,
    pub invalidated_ids: Vec<String>,
    pub preserved_ids: Vec<String>,
}

#[derive(Debug)]
struct LiveConnEntry {
    info: TrackedConnInfo,
    cancel_tx: Option<oneshot::Sender<()>>,
}

#[derive(Debug, Default)]
struct TrackerState {
    next_id: u64,
    conns: BTreeMap<String, LiveConnEntry>,
    last_invalidation: InvalidationReport,
}

/// Thread-safe active connection registry powering **selective connection invalidation**.
///
/// Tracks `(conn_id, query, selected_outbound, cancel_token)` for every active stream.
/// When routing mode, selected outbound, or rule leases change, ONLY connections whose
/// resolved outbound changed are cancelled; unaffected connections continue uninterrupted.
#[derive(Debug, Default, Clone)]
pub struct ConnectionTracker {
    inner: Arc<Mutex<TrackerState>>,
}

impl ConnectionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a newly established stream, returning `(conn_id, cancel_rx)`.
    pub fn register(
        &self,
        query: RouteQuery,
        selected_outbound: String,
    ) -> (String, oneshot::Receiver<()>) {
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let mut st = self.inner.lock().expect("tracker lock poisoned");
        st.next_id += 1;
        let conn_id = format!("conn_{}", st.next_id);
        st.conns.insert(
            conn_id.clone(),
            LiveConnEntry {
                info: TrackedConnInfo {
                    conn_id: conn_id.clone(),
                    query,
                    selected_outbound,
                    started_at_ms: unix_now_ms(),
                },
                cancel_tx: Some(cancel_tx),
            },
        );
        (conn_id, cancel_rx)
    }

    /// Remove a connection once its bidirectional copy finishes or is cancelled.
    pub fn unregister(&self, conn_id: &str) {
        if let Ok(mut st) = self.inner.lock() {
            st.conns.remove(conn_id);
        }
    }

    /// Return snapshots of all currently active connections.
    pub fn list(&self) -> Vec<TrackedConnInfo> {
        self.inner
            .lock()
            .map(|st| st.conns.values().map(|e| e.info.clone()).collect())
            .unwrap_or_default()
    }

    pub fn active_count(&self) -> usize {
        self.inner.lock().map(|st| st.conns.len()).unwrap_or(0)
    }

    pub fn last_invalidation(&self) -> InvalidationReport {
        self.inner
            .lock()
            .map(|st| st.last_invalidation.clone())
            .unwrap_or_default()
    }

    /// Re-evaluate all active connections against the new routing engine/mode/primary outbound
    /// and immediately cancel ONLY connections whose routing decision changed.
    pub fn reconcile_routing(
        &self,
        new_engine: &RoutingEngine,
        new_mode: RoutingMode,
        new_primary_outbound: &str,
    ) -> InvalidationReport {
        let mut st = self.inner.lock().expect("tracker lock poisoned");
        let active: Vec<ActiveConnection> = st
            .conns
            .values()
            .map(|e| ActiveConnection {
                conn_id: e.info.conn_id.clone(),
                query: e.info.query.clone(),
                current_outbound: e.info.selected_outbound.clone(),
            })
            .collect();

        let invalidated_ids =
            compute_invalidated_connections(&active, new_engine, new_mode, new_primary_outbound);
        let mut preserved_ids = Vec::new();
        for conn in &active {
            if !invalidated_ids.contains(&conn.conn_id) {
                preserved_ids.push(conn.conn_id.clone());
            }
        }

        for id in &invalidated_ids {
            if let Some(entry) = st.conns.get_mut(id)
                && let Some(tx) = entry.cancel_tx.take()
            {
                let _ = tx.send(());
            }
        }

        let report = InvalidationReport {
            total_active: active.len(),
            invalidated_ids,
            preserved_ids,
        };
        st.last_invalidation = report.clone();
        report
    }

    /// Cancel every active connection (used during graceful daemon shutdown).
    pub fn cancel_all(&self) -> usize {
        let mut st = self.inner.lock().expect("tracker lock poisoned");
        let mut count = 0;
        for entry in st.conns.values_mut() {
            if let Some(tx) = entry.cancel_tx.take() {
                let _ = tx.send(());
                count += 1;
            }
        }
        count
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
