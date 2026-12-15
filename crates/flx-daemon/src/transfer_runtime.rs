//! Bounded daemon runtime state for `sovereign.transfer.v1` sessions and Web Share.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flx_mesh::{TransferManifest, TransferQosArbiter, TransferState, TransferStatusView};
use tokio::sync::RwLock;

use crate::web_share::{WebShareHandle, WebShareStatusView};

pub const MAX_TRACKED_TRANSFERS: usize = 64;

/// Tracked in-memory transfer session state (`#[serde(skip)]` keeps runtime state non-deserializable).
#[derive(Debug, Clone)]
pub struct TrackedTransfer {
    pub manifest: TransferManifest,
    pub state: TransferState,
    pub skip_zero_bytes: bool,
}

impl TrackedTransfer {
    pub fn to_view(&self) -> TransferStatusView {
        TransferStatusView {
            transfer_id: self.manifest.transfer_id.clone(),
            blake3_root: self.manifest.blake3_root.clone(),
            state: self.state,
            carrier: self.manifest.carrier,
            qos_class: self.manifest.qos_class,
            total_bytes: self.manifest.total_bytes,
            chunk_size_bytes: self.manifest.chunk_size_bytes,
            chunk_count: self.manifest.chunk_count,
            completed_chunks: self.manifest.chunk_bitmap.completed_count(),
            chunk_bitmap: self.manifest.chunk_bitmap.to_base64url(),
            file_count: self.manifest.files.len(),
            skip_zero_bytes: self.skip_zero_bytes,
        }
    }
}

/// Shared daemon transfer subsystem: sandbox root, active transfer ledger, QoS arbiter,
/// and default-OFF on-demand Web Share handle.
#[derive(Debug)]
pub struct TransferRuntime {
    pub sandbox_root: Mutex<Option<PathBuf>>,
    pub sessions: RwLock<BTreeMap<String, TrackedTransfer>>,
    pub web_share: RwLock<Option<WebShareHandle>>,
    pub qos_arbiter: Arc<TransferQosArbiter>,
}

impl Default for TransferRuntime {
    fn default() -> Self {
        Self {
            sandbox_root: Mutex::new(None),
            sessions: RwLock::new(BTreeMap::new()),
            web_share: RwLock::new(None),
            qos_arbiter: Arc::new(TransferQosArbiter::new()),
        }
    }
}

impl TransferRuntime {
    pub fn set_sandbox_root(&self, dir: PathBuf) {
        if let Ok(mut g) = self.sandbox_root.lock() {
            *g = Some(dir);
        }
    }

    pub fn sandbox_root(&self) -> Option<PathBuf> {
        self.sandbox_root.lock().ok().and_then(|g| g.clone())
    }

    pub async fn known_transfer_ids(&self) -> HashSet<String> {
        self.sessions.read().await.keys().cloned().collect()
    }

    pub async fn status_views(&self) -> Vec<TransferStatusView> {
        self.sessions
            .read()
            .await
            .values()
            .map(TrackedTransfer::to_view)
            .collect()
    }

    pub async fn web_share_status(&self) -> WebShareStatusView {
        self.web_share
            .read()
            .await
            .as_ref()
            .map(WebShareHandle::status_view)
            .unwrap_or_default()
    }

    pub async fn shutdown(&self) {
        if let Some(mut handle) = self.web_share.write().await.take() {
            handle.stop("daemon_shutdown").await;
        }
    }
}
