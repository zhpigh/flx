use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_i18n::{MessageKey, ResponseCode, params, redact_sensitive};
use tokio::sync::{RwLock, oneshot};

use crate::config::RoutingMode;
use crate::routing::is_auto_policy_target;
use crate::safety::engine::{ChangeOutcome, ControlPlane};
use crate::safety::state::{
    ControlPlaneState, bump_version, persist_profile_candidate, preempt_ai_state,
    prune_expired_leases, record_audit, unix_now_ms,
};
use crate::safety::{Actor, GuardrailError, PendingTransaction, Snapshot};

impl ControlPlane {
    pub async fn propose_mode_switch(
        &self,
        actor: &Actor,
        target_mode: RoutingMode,
        reason: &str,
    ) -> Result<ChangeOutcome, GuardrailError> {
        self.apply_high_impact_change(actor, Some(target_mode), None, reason, "mode_switch")
            .await
    }

    pub async fn propose_select_node(
        &self,
        actor: &Actor,
        node_name: &str,
        reason: &str,
    ) -> Result<ChangeOutcome, GuardrailError> {
        self.apply_high_impact_change(
            actor,
            None,
            Some(node_name.to_string()),
            reason,
            "select_node",
        )
        .await
    }

    async fn apply_high_impact_change(
        &self,
        actor: &Actor,
        mode_change: Option<RoutingMode>,
        outbound_change: Option<String>,
        reason: &str,
        stage: &str,
    ) -> Result<ChangeOutcome, GuardrailError> {
        let started = Instant::now();
        let mut st = self.inner.write().await;
        prune_expired_leases(&mut st);

        if let Some(ref node_name) = outbound_change
            && !is_auto_policy_target(node_name)
            && !st.profile.nodes.iter().any(|n| n.name == *node_name)
        {
            return Err(GuardrailError::not_found(node_name));
        }

        if actor.is_human() {
            // Preempt & restore any unconfirmed AI 2PC state BEFORE reading baseline or snapshotting
            let preempted = preempt_ai_state(&mut st, actor, reason);
            let target_mode = mode_change.unwrap_or(st.profile.mode);
            let target_outbound =
                outbound_change.unwrap_or_else(|| st.profile.selected_outbound.clone());
            let before = format!(
                "mode={},outbound={}",
                st.profile.mode.as_str(),
                st.profile.selected_outbound
            );
            let after = format!("mode={},outbound={target_outbound}", target_mode.as_str());

            let mut next_profile = st.profile.clone();
            next_profile.mode = target_mode;
            next_profile.selected_outbound = target_outbound.clone();
            persist_profile_candidate(&st, &next_profile)?;

            let snap_id = format!("snap_{}", st.next_seq);
            st.next_seq += 1;
            let snapshot = Snapshot {
                snapshot_id: snap_id.clone(),
                state_version: st.state_version,
                created_at_ms: unix_now_ms(),
                mode: st.profile.mode,
                selected_outbound: st.profile.selected_outbound.clone(),
                profile: st.profile.clone(),
            };
            st.snapshots.push(snapshot);

            st.profile = next_profile;
            bump_version(&mut st);
            let (msg_key, msg_params) = if stage == "select_node" {
                (
                    MessageKey::AuditNodeSelected,
                    params(&[("outbound", &target_outbound)]),
                )
            } else {
                (
                    MessageKey::AuditModeSwitchConfirmed,
                    params(&[("tx_id", "human_direct"), ("mode", target_mode.as_str())]),
                )
            };
            record_audit(
                &mut st,
                stage,
                ResponseCode::Ok,
                started.elapsed().as_millis() as u64,
                actor,
                reason,
                Some(snap_id.clone()),
                Some(before),
                Some(after),
                msg_key,
                msg_params,
            );
            return Ok(ChangeOutcome::Committed {
                state_version: st.state_version,
                snapshot_id: snap_id,
                preempted_leases: preempted,
            });
        }

        if st.pending_tx.is_some() {
            return Err(GuardrailError::conflict(
                "pending 2PC transaction already active",
            ));
        }

        let target_mode = mode_change.unwrap_or(st.profile.mode);
        let target_outbound =
            outbound_change.unwrap_or_else(|| st.profile.selected_outbound.clone());
        let before = format!(
            "mode={},outbound={}",
            st.profile.mode.as_str(),
            st.profile.selected_outbound
        );
        let after = format!("mode={},outbound={target_outbound}", target_mode.as_str());

        let snap_id = format!("snap_{}", st.next_seq);
        st.next_seq += 1;
        let snapshot = Snapshot {
            snapshot_id: snap_id.clone(),
            state_version: st.state_version,
            created_at_ms: unix_now_ms(),
            mode: st.profile.mode,
            selected_outbound: st.profile.selected_outbound.clone(),
            profile: st.profile.clone(),
        };
        st.snapshots.push(snapshot);

        let tx_id = format!("tx_{}", st.next_seq);
        st.next_seq += 1;
        let window = st.confirm_window;
        let deadline_ms =
            unix_now_ms().saturating_add(u64::try_from(window.as_millis()).unwrap_or(u64::MAX));
        let before_mode = st.profile.mode.as_str().to_string();

        st.profile.mode = target_mode;
        st.profile.selected_outbound = target_outbound.clone();
        bump_version(&mut st);

        let tx = PendingTransaction {
            tx_id: tx_id.clone(),
            snapshot_id: snap_id.clone(),
            actor_id: actor.actor_id(),
            reason: redact_sensitive(reason),
            deadline_ms,
            proposed_mode: target_mode,
            proposed_outbound: target_outbound,
        };
        let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
        st.pending_tx = Some(tx.clone());
        st.pending_cancel = Some(cancel_tx);

        record_audit(
            &mut st,
            "2pc_propose",
            ResponseCode::ApprovalRequired,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            Some(snap_id.clone()),
            Some(before),
            Some(after),
            MessageKey::AuditModeSwitchProposed,
            params(&[("before", &before_mode), ("after", target_mode.as_str())]),
        );

        let state_version = st.state_version;
        spawn_deadman_watchdog(Arc::clone(&self.inner), window, tx_id, snap_id, cancel_rx);
        Ok(ChangeOutcome::PendingConfirm { state_version, tx })
    }

    pub async fn confirm_transaction(
        &self,
        actor: &Actor,
        tx_id: &str,
    ) -> Result<(u64, RoutingMode, String), GuardrailError> {
        if !crate::is_valid_identifier_slug(tx_id) {
            return Err(GuardrailError::invalid_argument(
                "tx_id",
                "invalid tx_id slug",
            ));
        }
        let started = Instant::now();
        let mut st = self.inner.write().await;
        let caller_id = actor.actor_id();
        if !st
            .pending_tx
            .as_ref()
            .is_some_and(|p| p.tx_id == tx_id && (actor.is_human() || p.actor_id == caller_id))
        {
            return Err(GuardrailError::not_found(tx_id));
        }
        let tx = st.pending_tx.take().unwrap();
        if let Err(err) = persist_profile_candidate(&st, &st.profile) {
            st.pending_tx = Some(tx);
            return Err(err);
        }
        if let Some(cancel) = st.pending_cancel.take() {
            let _ = cancel.send(());
        }
        bump_version(&mut st);
        let mode = st.profile.mode;
        let outbound = st.profile.selected_outbound.clone();
        record_audit(
            &mut st,
            "2pc_confirm",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            "confirmed pending transaction",
            Some(tx.snapshot_id),
            None,
            Some(format!("mode={},outbound={outbound}", mode.as_str())),
            MessageKey::AuditModeSwitchConfirmed,
            params(&[("tx_id", tx_id), ("mode", mode.as_str())]),
        );
        Ok((st.state_version, mode, outbound))
    }

    pub async fn rollback(
        &self,
        actor: &Actor,
        snapshot_id: Option<&str>,
        reason: &str,
    ) -> Result<(u64, Snapshot), GuardrailError> {
        let started = Instant::now();
        let mut st = self.inner.write().await;
        let snap = match snapshot_id {
            Some(id) => st
                .snapshots
                .iter()
                .find(|s| s.snapshot_id == id)
                .cloned()
                .ok_or_else(|| GuardrailError::not_found(id))?,
            None => st
                .snapshots
                .last()
                .cloned()
                .ok_or_else(|| GuardrailError::not_found("latest_snapshot"))?,
        };

        let before = format!(
            "mode={},outbound={}",
            st.profile.mode.as_str(),
            st.profile.selected_outbound
        );
        let mut next_profile = st.profile.clone();
        next_profile.mode = snap.mode;
        next_profile.selected_outbound = snap.selected_outbound.clone();
        let prev_tx = st.pending_tx.take();
        if let Err(err) = persist_profile_candidate(&st, &next_profile) {
            st.pending_tx = prev_tx;
            return Err(err);
        }
        if let Some(cancel) = st.pending_cancel.take() {
            let _ = cancel.send(());
        }
        st.profile = next_profile;
        bump_version(&mut st);
        let after = format!(
            "mode={},outbound={}",
            st.profile.mode.as_str(),
            st.profile.selected_outbound
        );
        record_audit(
            &mut st,
            "manual_rollback",
            ResponseCode::RollbackTriggered,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            Some(snap.snapshot_id.clone()),
            Some(before),
            Some(after),
            MessageKey::AuditManualRollback,
            params(&[("snapshot_id", &snap.snapshot_id)]),
        );
        Ok((st.state_version, snap))
    }
}

fn spawn_deadman_watchdog(
    inner_ref: Arc<RwLock<ControlPlaneState>>,
    window: Duration,
    tx_id: String,
    snap_id: String,
    cancel_rx: oneshot::Receiver<()>,
) {
    crate::spawn_boxed(async move {
        tokio::select! {
            _ = cancel_rx => {}
            _ = tokio::time::sleep(window) => {
                let mut guard = inner_ref.write().await;
                if guard.pending_tx.as_ref().is_some_and(|p| p.tx_id == tx_id) {
                    let before_rb = format!(
                        "mode={},outbound={}",
                        guard.profile.mode.as_str(),
                        guard.profile.selected_outbound
                    );
                    if let Some(snap) = guard
                        .snapshots
                        .iter()
                        .find(|s| s.snapshot_id == snap_id)
                        .cloned()
                    {
                        guard.profile.mode = snap.mode;
                        guard.profile.selected_outbound = snap.selected_outbound;
                    }
                    guard.pending_tx = None;
                    guard.pending_cancel = None;
                    bump_version(&mut guard);
                    let after_rb = format!(
                        "mode={},outbound={}",
                        guard.profile.mode.as_str(),
                        guard.profile.selected_outbound
                    );
                    let watchdog = Actor::Ai("deadman_watchdog".to_string());
                    record_audit(
                        &mut guard,
                        "deadman_auto_rollback",
                        ResponseCode::RollbackTriggered,
                        window.as_millis() as u64,
                        &watchdog,
                        "2PC confirmation window expired",
                        Some(snap_id.clone()),
                        Some(before_rb),
                        Some(after_rb),
                        MessageKey::AuditAutoRollback,
                        params(&[("tx_id", &tx_id), ("snapshot_id", &snap_id)]),
                    );
                }
            }
        }
    });
}
