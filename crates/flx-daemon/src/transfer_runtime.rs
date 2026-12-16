//! Bounded daemon runtime state for `sovereign.transfer.v1` sessions and Web Share.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flx_core::{GuardrailError, PlaneContext, QosClass};
use flx_mesh::{
    DEFAULT_CHUNK_SIZE_BYTES, TransferCarrier, TransferManifest, TransferQosArbiter, TransferState,
    TransferStatusView, UntrustedTransferManifestDto, build_manifest_from_sandbox_file, encode_hex,
};
use serde_json::Value;
use tokio::sync::RwLock;

use crate::handlers_util::param_str;
use crate::web_share::{WebShareHandle, WebShareStatusView};

pub const MAX_TRACKED_TRANSFERS: usize = 64;

/// Tracked in-memory transfer session state (`#[serde(skip)]` keeps runtime state non-deserializable).
#[derive(Debug, Clone)]
pub struct TrackedTransfer {
    pub manifest: TransferManifest,
    pub state: TransferState,
    pub skip_zero_bytes: bool,
    pub owner_actor: String,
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
        self.status_views_for_actor(None).await
    }

    pub async fn status_views_for_actor(
        &self,
        owner_actor: Option<&str>,
    ) -> Vec<TransferStatusView> {
        self.sessions
            .read()
            .await
            .values()
            .filter(|t| owner_actor.is_none_or(|o| t.owner_actor == o))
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

pub(crate) fn reject_bare_host_path(p: &Value) -> Result<(), GuardrailError> {
    for forbidden in ["local_path", "source_path", "abs_path", "host_path"] {
        if p.get(forbidden).is_some_and(|v| !v.is_null()) {
            return Err(GuardrailError::invalid_argument(
                forbidden,
                "RSI #10 forbids bare host path reads; pass sandboxed rel_path only",
            ));
        }
    }
    Ok(())
}

pub(crate) fn parse_chunk_size_bytes(p: &Value) -> Result<u32, GuardrailError> {
    match p.get("chunk_size_bytes") {
        None | Some(Value::Null) => Ok(DEFAULT_CHUNK_SIZE_BYTES),
        Some(v) => {
            let raw = v.as_u64().ok_or_else(|| {
                GuardrailError::invalid_argument(
                    "INVALID_CHUNK_SIZE",
                    "chunk_size_bytes must be a positive integer",
                )
            })?;
            u32::try_from(raw).map_err(|_| {
                GuardrailError::invalid_argument(
                    "INVALID_CHUNK_SIZE",
                    "chunk_size_bytes exceeds u32 range",
                )
            })
        }
    }
}

pub(crate) fn generate_transfer_id() -> String {
    let mut raw = [0u8; 12];
    let _ = getrandom::fill(&mut raw);
    format!("tr-{}", encode_hex(&raw))
}

pub(crate) async fn build_offer_manifest(
    transfer: &TransferRuntime,
    p: &Value,
    ctx: &PlaneContext,
    existing_ids: &HashSet<String>,
) -> Result<TransferManifest, GuardrailError> {
    if let Some(mval) = p.get("manifest") {
        let dto: UntrustedTransferManifestDto = serde_json::from_value(mval.clone())
            .map_err(|e| GuardrailError::invalid_argument("manifest", &e.to_string()))?;
        return dto
            .into_validated_manifest(Some(existing_ids))
            .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()));
    }
    if let Some(rel) = param_str(p, "rel_path") {
        let root = transfer.sandbox_root().ok_or_else(|| {
            GuardrailError::invalid_argument("sandbox_root", "transfer sandbox not configured")
        })?;
        let tid = param_str(p, "transfer_id")
            .map(ToOwned::to_owned)
            .unwrap_or_else(generate_transfer_id);
        if existing_ids.contains(&tid) {
            return Err(GuardrailError::invalid_argument(
                "DUPLICATE_TRANSFER_ID",
                "duplicate transfer_id",
            ));
        }
        let csize = parse_chunk_size_bytes(p)?;
        let carrier = TransferCarrier::parse(param_str(p, "carrier").unwrap_or("lan_wifi"))
            .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()))?;
        let qos = ctx.qos_class.unwrap_or(QosClass::Bulk);
        let rel_owned = rel.to_string();
        let (m, _) = tokio::task::spawn_blocking(move || {
            build_manifest_from_sandbox_file(&root, &rel_owned, &tid, csize, carrier, qos)
        })
        .await
        .map_err(|e| GuardrailError::invalid_argument("manifest", &e.to_string()))?
        .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()))?;
        return Ok(m);
    }
    Err(GuardrailError::invalid_argument(
        "manifest",
        "provide manifest or sandboxed rel_path",
    ))
}
