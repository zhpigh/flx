//! Fail-closed runtime verification, quota/rate-limit enforcement, and revocation operations
//! for `BrainLeaseManager`.

use constant_time_eq::constant_time_eq;

use crate::compact_sort;
use crate::safety::Actor;

use super::BrainError;
use super::guard::{validate_bot_target, validate_strict_brain_slug, validate_trimmed_non_empty};
use super::lease::BrainLeaseManager;
use super::lease_types::{
    BrainLeaseKind, BrainLeaseToken, BrainLeaseVerifyOutcome, BrainLeaseVerifyRequest,
    BrainLeaseView, WearableRelayPlan,
};
use super::sync::BrainSyncStore;

impl BrainLeaseManager {
    #[inline(never)]
    pub fn verify_and_consume_at(
        &mut self,
        raw_token: &str,
        req: &BrainLeaseVerifyRequest,
        sync_store: &BrainSyncStore,
        now_ms: u64,
    ) -> Result<BrainLeaseVerifyOutcome, BrainError> {
        if raw_token.is_empty() || raw_token.trim() != raw_token {
            return Err(BrainError::InvalidLeaseToken);
        }
        let presented = BrainLeaseToken::derive_verifier(raw_token);
        let mut matched_idx: Option<usize> = None;
        for (idx, rec) in self.leases.iter().enumerate() {
            if constant_time_eq(&rec.token_verifier, &presented) {
                matched_idx = Some(idx);
            }
        }
        let idx = matched_idx.ok_or(BrainError::InvalidLeaseToken)?;
        if now_ms < self.high_water_ms {
            return Err(BrainError::ClockRollbackDetected);
        }
        let rec = &mut self.leases[idx];

        if now_ms < rec.issued_at_ms || now_ms < rec.last_seen_ms {
            return Err(BrainError::ClockRollbackDetected);
        }
        if rec.revoked {
            return Err(BrainError::LeaseRevoked);
        }
        if let Some(ref did) = rec.device_id
            && sync_store.is_device_revoked(did)
        {
            return Err(BrainError::DeviceRevoked(sync_store.sync_epoch()));
        }
        if let Some(ref pid) = rec.parent_device_id
            && sync_store.is_device_revoked(pid)
        {
            return Err(BrainError::DeviceRevoked(sync_store.sync_epoch()));
        }
        if now_ms >= rec.expires_at_ms {
            return Err(BrainError::LeaseExpired);
        }
        if rec.calls_used >= rec.max_calls {
            return Err(BrainError::LeaseQuotaExhausted);
        }
        if rec.pure_inference_no_tools
            && (req.request_tools || req.request_shell || req.request_filesystem)
        {
            return Err(BrainError::SandboxToolEscalationDenied);
        }
        if rec.zero_key_only && req.request_raw_key {
            return Err(BrainError::KeyExposureForbidden);
        }
        if !rec.allowed_models.is_empty() {
            let model = req
                .model
                .as_deref()
                .ok_or(BrainError::InvalidArgument("model"))?;
            validate_trimmed_non_empty("model", model, 128)?;
            if !rec
                .allowed_models
                .iter()
                .any(|m| m.eq_ignore_ascii_case(model))
            {
                return Err(BrainError::ModelNotAllowed);
            }
        }
        let canonical_bot_target = if rec.kind == BrainLeaseKind::PrivateBotBridge {
            let target = req
                .target_url
                .as_deref()
                .ok_or(BrainError::InvalidArgument("target_url"))?;
            Some(validate_bot_target(target, &rec.allowed_targets)?)
        } else {
            None
        };
        let wearable_relay = if rec.kind == BrainLeaseKind::WearableRelay {
            let wid = rec.device_id.as_deref().unwrap_or_default();
            let pid = rec.parent_device_id.as_deref().unwrap_or_default();
            sync_store.verify_wearable_parent_active(wid, pid)?;
            Some(WearableRelayPlan {
                wearable_device_id: wid.to_string(),
                parent_device_id: pid.to_string(),
                hops: vec![
                    cat3("wearable:", wid, ""),
                    cat3("parent:", pid, ""),
                    "flx_mesh:home_gpu_or_cloud".to_string(),
                ],
                zero_key_enforced: true,
                fallback_hop: cat3("parent:", pid, "->cloud_direct"),
            })
        } else {
            None
        };

        if now_ms.saturating_sub(rec.rate_window_start_ms) >= 60_000 {
            rec.rate_window_start_ms = now_ms;
            rec.rate_window_count = 0;
        }
        if rec.rate_window_count >= rec.rate_limit_per_min {
            return Err(BrainError::RateLimitExceeded);
        }

        rec.last_seen_ms = now_ms;
        rec.rate_window_count = rec.rate_window_count.saturating_add(1);
        if req.consume {
            rec.calls_used = rec.calls_used.saturating_add(1);
        }
        let lease_id = rec.lease_id.clone();
        let outcome = BrainLeaseVerifyOutcome {
            valid: true,
            lease_id: lease_id.clone(),
            kind: rec.kind,
            remaining_calls: rec.max_calls.saturating_sub(rec.calls_used),
            expires_at_ms: rec.expires_at_ms,
            pure_inference_no_tools: rec.pure_inference_no_tools,
            zero_key_only: rec.zero_key_only,
            canonical_bot_target,
            upstream_slot_id: rec.api_slot_id.clone(),
            wearable_relay,
        };
        self.high_water_ms = now_ms;
        self.record_audit(
            &lease_id,
            "verify",
            outcome.remaining_calls.to_string(),
            now_ms,
        );
        Ok(outcome)
    }

    #[inline(never)]
    pub fn revoke_lease(
        &mut self,
        lease_id: &str,
        reason: &str,
        actor: &Actor,
        now_ms: u64,
    ) -> Result<BrainLeaseView, BrainError> {
        if !actor.is_human() {
            return Err(BrainError::HumanOnly("brain.lease.revoke"));
        }
        validate_strict_brain_slug("lease_id", lease_id)?;
        validate_trimmed_non_empty("reason", reason, 256)?;
        let rec = self
            .leases
            .iter_mut()
            .find(|r| r.lease_id == lease_id)
            .ok_or(BrainError::LeaseNotFound)?;
        rec.revoked = true;
        rec.revoke_reason = Some(reason.to_string());
        let view = rec.to_view();
        self.record_audit(lease_id, "revoke", reason.to_string(), now_ms);
        Ok(view)
    }

    #[inline(never)]
    pub fn revoke_leases_for_devices(
        &mut self,
        revoked_devices: &[String],
        reason: &str,
        now_ms: u64,
    ) -> Vec<String> {
        let mut revoked_ids = Vec::new();
        for rec in &mut self.leases {
            let hit = rec
                .device_id
                .as_ref()
                .is_some_and(|d| revoked_devices.iter().any(|r| r == d))
                || rec
                    .parent_device_id
                    .as_ref()
                    .is_some_and(|p| revoked_devices.iter().any(|r| r == p));
            if hit && !rec.revoked {
                rec.revoked = true;
                rec.revoke_reason = Some(reason.to_string());
                revoked_ids.push(rec.lease_id.clone());
            }
        }
        compact_sort(&mut revoked_ids);
        for id in &revoked_ids {
            self.record_audit(id, "device_cascade_revoke", reason.to_string(), now_ms);
        }
        revoked_ids
    }
}

#[inline(never)]
fn cat3(a: &str, b: &str, c: &str) -> String {
    let mut s = String::with_capacity(a.len() + b.len() + c.len());
    s.push_str(a);
    s.push_str(b);
    s.push_str(c);
    s
}
