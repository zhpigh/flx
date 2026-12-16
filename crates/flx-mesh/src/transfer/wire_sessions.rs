//! Session slot state machine (`Reserving` -> `Active` -> `Finalizing`) for `SovereignTransferServer` (RSI #16).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Mutex as AsyncMutex;

use crate::transfer::contract::TransferState;
use crate::transfer::error::TransferError;
use crate::transfer::storage::TransferPartReceiver;

pub const MAX_SERVER_SESSIONS: usize = 16;
pub const SERVER_SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub(crate) struct ActiveReceiverSession {
    pub receiver: TransferPartReceiver,
    pub owner_actor: Option<String>,
    pub in_progress_hashers: HashMap<u32, (blake3::Hasher, usize)>,
    pub last_activity: Instant,
}

pub(crate) type SessionArc = Arc<AsyncMutex<ActiveReceiverSession>>;

#[derive(Debug)]
pub(crate) enum SessionSlot {
    /// Atomic placeholder held under lock before reading hash batches or touching disk (RSI #16).
    Reserving { started_at: Instant },
    /// Live transfer receiving slices.
    Active(SessionArc),
    /// Held across `.await` during `finalize()` to block concurrent cancel/re-offer races (RSI #16).
    Finalizing,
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
        SessionSlot::Active(_) => Some(TransferState::InProgress),
        SessionSlot::Finalizing => Some(TransferState::Finalizing),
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
        Some(SessionSlot::Finalizing) => Err(TransferError::Protocol(
            "cannot cancel transfer while finalizing".into(),
        )),
        Some(SessionSlot::Reserving { .. }) => Err(TransferError::Protocol(
            "cannot cancel transfer while reserving".into(),
        )),
        Some(SessionSlot::Active(arc)) => {
            if let Ok(sess) = arc.try_lock()
                && let Some(ref owner) = sess.owner_actor
                && actor != Some(owner.as_str())
            {
                return Err(TransferError::UntrustedCaller(
                    "cross-actor transfer cancel refused".into(),
                ));
            }
            g.remove(tid);
            Ok(())
        }
    }
}

pub(crate) fn begin_finalize_in_table(
    sessions: &SessionTable,
    tid: &str,
) -> Result<ActiveReceiverSession, TransferError> {
    let mut guard = sessions
        .lock()
        .map_err(|_| TransferError::Protocol("session lock poisoned".into()))?;
    match guard.get(tid) {
        None => return Err(TransferError::NotFound(tid.to_string())),
        Some(SessionSlot::Finalizing) => {
            return Err(TransferError::Protocol(
                "transfer already finalizing".into(),
            ));
        }
        Some(SessionSlot::Reserving { .. }) => {
            return Err(TransferError::Protocol("transfer still reserving".into()));
        }
        Some(SessionSlot::Active(arc)) if Arc::strong_count(arc) > 1 => {
            return Err(TransferError::Protocol(
                "session still busy during finalize".into(),
            ));
        }
        Some(SessionSlot::Active(_)) => {}
    }
    let Some(SessionSlot::Active(sess_arc)) =
        guard.insert(tid.to_string(), SessionSlot::Finalizing)
    else {
        return Err(TransferError::NotFound(tid.to_string()));
    };
    match Arc::try_unwrap(sess_arc) {
        Ok(m) => Ok(m.into_inner()),
        Err(arc) => {
            guard.insert(tid.to_string(), SessionSlot::Active(arc));
            Err(TransferError::Protocol(
                "session still busy during finalize".into(),
            ))
        }
    }
}

pub(crate) async fn evict_idle_sessions(sessions: &SessionTable) {
    let mut expired = Vec::new();
    let active_entries: Vec<(String, SessionArc)> = {
        let Ok(g) = sessions.lock() else { return };
        let mut out = Vec::new();
        for (k, slot) in g.iter() {
            match slot {
                SessionSlot::Reserving { started_at }
                    if started_at.elapsed() > SERVER_SESSION_IDLE_TIMEOUT =>
                {
                    expired.push(k.clone());
                }
                SessionSlot::Active(arc) => out.push((k.clone(), Arc::clone(arc))),
                SessionSlot::Reserving { .. } | SessionSlot::Finalizing => {}
            }
        }
        out
    };
    for (tid, arc) in active_entries {
        if let Ok(g) = arc.try_lock()
            && g.last_activity.elapsed() > SERVER_SESSION_IDLE_TIMEOUT
        {
            expired.push(tid);
        }
    }
    if !expired.is_empty()
        && let Ok(mut g) = sessions.lock()
    {
        for tid in expired {
            if !matches!(g.get(&tid), Some(SessionSlot::Finalizing)) {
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
        sessions
            .lock()
            .unwrap()
            .insert(tid.to_string(), SessionSlot::Finalizing);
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
            begin_finalize_in_table(&sessions, tid)
                .unwrap_err()
                .error_code(),
            "PROTOCOL_ERROR"
        );
    }
}
