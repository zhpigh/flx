//! Session slot state machine (`Reserving` -> `Active` -> `Finalizing`) for `SovereignTransferServer` (RSI #16).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Mutex as AsyncMutex;

use crate::transfer::contract::TransferState;
use crate::transfer::error::TransferError;
use crate::transfer::storage::TransferPartReceiver;
use crate::transfer::wire_codec::WireCompletePayload;

pub const MAX_SERVER_SESSIONS: usize = 16;
pub const SERVER_SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub(crate) struct ActiveReceiverSession {
    pub receiver: TransferPartReceiver,
    pub in_progress_hashers: HashMap<u32, (blake3::Hasher, usize)>,
    pub last_activity: Instant,
}

#[derive(Debug)]
pub(crate) struct ActiveSessionHandle {
    pub in_flight: AtomicUsize,
    pub inner: AsyncMutex<Option<ActiveReceiverSession>>,
}

impl ActiveSessionHandle {
    pub(crate) fn new(session: ActiveReceiverSession) -> Arc<Self> {
        Arc::new(Self {
            in_flight: AtomicUsize::new(0),
            inner: AsyncMutex::new(Some(session)),
        })
    }
}

pub(crate) struct InFlightSliceGuard(SessionArc);

impl InFlightSliceGuard {
    pub(crate) fn new(session: SessionArc) -> Self {
        Self(session)
    }
}

impl Drop for InFlightSliceGuard {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) type SessionArc = Arc<ActiveSessionHandle>;

pub(crate) fn acquire_active_slice_session(
    sessions: &SessionTable,
    tid: &str,
) -> Option<(SessionArc, InFlightSliceGuard)> {
    let g = sessions.lock().ok()?;
    match g.get(tid)? {
        SessionSlot::Active { session, .. } => {
            session.in_flight.fetch_add(1, Ordering::AcqRel);
            let arc = Arc::clone(session);
            Some((Arc::clone(&arc), InFlightSliceGuard::new(arc)))
        }
        SessionSlot::Reserving { .. } | SessionSlot::Finalizing { .. } => None,
    }
}

#[derive(Debug)]
pub(crate) enum SessionSlot {
    /// Atomic placeholder held under lock before reading hash batches or touching disk (RSI #16).
    Reserving {
        started_at: Instant,
        owner_actor: Option<String>,
    },
    /// Live transfer receiving slices (owner_actor hoisted to outer slot for lock-free auth).
    Active {
        session: SessionArc,
        owner_actor: Option<String>,
    },
    /// Held across `.await` during `finalize()` to block concurrent cancel/re-offer races (RSI #16).
    Finalizing { owner_actor: Option<String> },
}

impl SessionSlot {
    pub(crate) fn owner_actor(&self) -> Option<&str> {
        match self {
            Self::Reserving { owner_actor, .. }
            | Self::Active { owner_actor, .. }
            | Self::Finalizing { owner_actor } => owner_actor.as_deref(),
        }
    }
}

pub(crate) type SessionTable = Arc<Mutex<HashMap<String, SessionSlot>>>;

pub(crate) struct SlotCleanupGuard {
    sessions: SessionTable,
    tid: String,
    armed: bool,
}

impl SlotCleanupGuard {
    pub(crate) fn new(sessions: SessionTable, tid: String) -> Self {
        Self {
            sessions,
            tid,
            armed: true,
        }
    }

    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for SlotCleanupGuard {
    fn drop(&mut self) {
        if self.armed
            && let Ok(mut g) = self.sessions.lock()
        {
            g.remove(&self.tid);
        }
    }
}

pub(crate) fn inspect_session_state(sessions: &SessionTable, tid: &str) -> Option<TransferState> {
    let g = sessions.lock().ok()?;
    match g.get(tid)? {
        SessionSlot::Reserving { .. } => Some(TransferState::Offered),
        SessionSlot::Active { .. } => Some(TransferState::InProgress),
        SessionSlot::Finalizing { .. } => Some(TransferState::Finalizing),
    }
}

pub(crate) fn cancel_session_in_table(
    sessions: &SessionTable,
    tid: &str,
    actor: Option<&str>,
) -> Result<(), TransferError> {
    if !flx_core::is_valid_identifier_slug(tid) {
        return Err(TransferError::InvalidTransferId(
            "invalid transfer_id slug".into(),
        ));
    }
    if let Some(a) = actor
        && !flx_core::is_valid_identifier_slug(a)
    {
        return Err(TransferError::UntrustedCaller(
            "invalid owner_actor slug".into(),
        ));
    }
    let mut g = sessions
        .lock()
        .map_err(|_| TransferError::Protocol("session lock poisoned".into()))?;
    match g.get(tid) {
        None => Err(TransferError::NotFound(tid.to_string())),
        Some(slot) => {
            // P1-2: Synchronous outer-lock owner check (no try_lock fail-open, uniform NotFound).
            if let Some(owner) = slot.owner_actor()
                && actor != Some(owner)
            {
                return Err(TransferError::NotFound(tid.to_string()));
            }
            match slot {
                SessionSlot::Finalizing { .. } => Err(TransferError::Protocol(
                    "cannot cancel transfer while finalizing".into(),
                )),
                SessionSlot::Reserving { .. } => Err(TransferError::Protocol(
                    "cannot cancel transfer while reserving".into(),
                )),
                SessionSlot::Active { .. } => {
                    g.remove(tid);
                    Ok(())
                }
            }
        }
    }
}

pub(crate) fn begin_finalize_in_table(
    sessions: &SessionTable,
    tid: &str,
) -> Result<SessionArc, TransferError> {
    let mut guard = sessions
        .lock()
        .map_err(|_| TransferError::Protocol("session lock poisoned".into()))?;
    let owner_actor = match guard.get(tid) {
        None => return Err(TransferError::NotFound(tid.to_string())),
        Some(SessionSlot::Finalizing { .. }) => {
            return Err(TransferError::Protocol(
                "transfer already finalizing".into(),
            ));
        }
        Some(SessionSlot::Reserving { .. }) => {
            return Err(TransferError::Protocol("transfer still reserving".into()));
        }
        Some(SessionSlot::Active { session, .. })
            if session.in_flight.load(Ordering::Acquire) > 0 =>
        {
            return Err(TransferError::Protocol(
                "session still busy during finalize".into(),
            ));
        }
        Some(SessionSlot::Active { owner_actor, .. }) => owner_actor.clone(),
    };
    let Some(SessionSlot::Active {
        session: sess_arc, ..
    }) = guard.insert(
        tid.to_string(),
        SessionSlot::Finalizing {
            owner_actor: owner_actor.clone(),
        },
    )
    else {
        return Err(TransferError::NotFound(tid.to_string()));
    };
    Ok(sess_arc)
}

pub(crate) async fn finalize_session_in_table(
    sessions: &SessionTable,
    tid: &str,
) -> Result<WireCompletePayload, TransferError> {
    // RSI #16 / P2-2: Atomically transition Active -> Finalizing via in_flight counter (no Arc::strong_count race).
    let sess_arc = begin_finalize_in_table(sessions, tid)?;
    let _finalizing_guard = SlotCleanupGuard::new(Arc::clone(sessions), tid.to_string());
    let sess = {
        let mut inner_guard = sess_arc.inner.lock().await;
        inner_guard
            .take()
            .ok_or_else(|| TransferError::NotFound(tid.to_string()))?
    };
    let tid_owned = tid.to_string();
    tokio::task::spawn_blocking(move || {
        let skipped = sess.receiver.skipped_zero_bytes();
        let root = sess.receiver.manifest().blake3_root.clone();
        let rel = sess.receiver.manifest().files[0].rel_path.clone();
        let _final_path = sess.receiver.finalize()?;
        Ok(WireCompletePayload {
            transfer_id: tid_owned,
            blake3_root: root,
            final_rel_path: rel,
            skipped_zero_bytes: skipped,
        })
    })
    .await
    .map_err(|e| TransferError::Protocol(format!("finalize join error: {e}")))?
}

pub(crate) async fn evict_idle_sessions(sessions: &SessionTable) {
    let mut expired_reserving: Vec<(String, Instant)> = Vec::new();
    let active_entries: Vec<(String, SessionArc)> = {
        let Ok(g) = sessions.lock() else { return };
        let mut out = Vec::new();
        for (k, slot) in g.iter() {
            match slot {
                SessionSlot::Reserving { started_at, .. }
                    if started_at.elapsed() > SERVER_SESSION_IDLE_TIMEOUT =>
                {
                    expired_reserving.push((k.clone(), *started_at));
                }
                SessionSlot::Active { session, .. } => out.push((k.clone(), Arc::clone(session))),
                SessionSlot::Reserving { .. } | SessionSlot::Finalizing { .. } => {}
            }
        }
        out
    };
    let mut expired_active: Vec<(String, SessionArc)> = Vec::new();
    for (tid, arc) in active_entries {
        let is_idle = arc.in_flight.load(Ordering::Acquire) == 0
            && arc.inner.try_lock().is_ok_and(|g| {
                g.as_ref()
                    .is_some_and(|s| s.last_activity.elapsed() > SERVER_SESSION_IDLE_TIMEOUT)
            });
        if is_idle {
            expired_active.push((tid, arc));
        }
    }
    if (!expired_reserving.is_empty() || !expired_active.is_empty())
        && let Ok(mut g) = sessions.lock()
    {
        for (tid, orig_started) in expired_reserving {
            if matches!(
                g.get(&tid),
                Some(SessionSlot::Reserving { started_at, .. }) if *started_at == orig_started
            ) {
                g.remove(&tid);
            }
        }
        for (tid, orig_arc) in expired_active {
            if matches!(
                g.get(&tid),
                Some(SessionSlot::Active { session, .. })
                    if Arc::ptr_eq(session, &orig_arc)
                        && orig_arc.in_flight.load(Ordering::Acquire) == 0
            ) {
                g.remove(&tid);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finalizing_slot_blocks_cancel_and_re_finalize_fail_closed() {
        let sessions: SessionTable = Arc::new(Mutex::new(HashMap::new()));
        let tid = "rsi16-finalizing-race-0001";
        sessions.lock().unwrap().insert(
            tid.to_string(),
            SessionSlot::Finalizing {
                owner_actor: Some("human:alice".into()),
            },
        );
        assert_eq!(
            inspect_session_state(&sessions, tid),
            Some(TransferState::Finalizing)
        );
        assert_eq!(
            cancel_session_in_table(&sessions, tid, Some("human:alice"))
                .unwrap_err()
                .error_code(),
            "PROTOCOL_ERROR"
        );
        assert_eq!(
            cancel_session_in_table(&sessions, tid, Some("human:bob"))
                .unwrap_err()
                .error_code(),
            "NOT_FOUND"
        );
        assert_eq!(
            begin_finalize_in_table(&sessions, tid)
                .unwrap_err()
                .error_code(),
            "PROTOCOL_ERROR"
        );
    }

    #[tokio::test]
    async fn p2_2_evict_idle_sessions_respects_ptr_eq_and_in_flight_finalize_gate() {
        let dir = std::env::temp_dir().join(format!("flx-ws-p22-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("out.bin"), b"hello-wave22").unwrap();
        let (manifest, hashes) = crate::transfer::build_manifest_from_sandbox_file(
            &dir,
            "out.bin",
            "w22-ptr-eq-01",
            crate::transfer::DEFAULT_CHUNK_SIZE_BYTES,
            crate::transfer::TransferCarrier::LanWifi,
            flx_core::QosClass::Bulk,
        )
        .unwrap();
        let dst = dir.join("recv");
        std::fs::create_dir_all(&dst).unwrap();
        let (rx, _plan) = TransferPartReceiver::prepare(&dst, manifest, hashes).unwrap();
        let sess_arc = ActiveSessionHandle::new(ActiveReceiverSession {
            receiver: rx,
            in_progress_hashers: HashMap::new(),
            last_activity: Instant::now(),
        });
        let sessions: SessionTable = Arc::new(Mutex::new(HashMap::new()));
        sessions.lock().unwrap().insert(
            "w22-ptr-eq-01".into(),
            SessionSlot::Active {
                session: Arc::clone(&sess_arc),
                owner_actor: Some("human:alice".into()),
            },
        );
        // Simulate evict_idle_sessions holding an extra Arc clone (strong_count > 1)
        let _extra_clone = Arc::clone(&sess_arc);
        assert!(Arc::strong_count(&sess_arc) >= 3);
        // With in_flight == 0, begin_finalize_in_table MUST succeed despite strong_count > 1!
        let taken = begin_finalize_in_table(&sessions, "w22-ptr-eq-01").unwrap();
        assert!(Arc::ptr_eq(&taken, &sess_arc));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
