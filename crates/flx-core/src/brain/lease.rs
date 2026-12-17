//! Capabilities 2, 3, and 4 (wearable relay): Ephemeral time- and call-bounded lease issuance
//! and host-only upstream secret slot registry.

use zeroize::Zeroize;

use crate::compact_sort;
use crate::safety::Actor;

use super::guard::{
    UpstreamSecretSlot, validate_allowed_targets, validate_strict_brain_slug,
    validate_trimmed_non_empty,
};
use super::lease_types::{
    BrainLeaseAuditEntry, BrainLeaseIssueOutcome, BrainLeaseKind, BrainLeaseRecord, BrainLeaseSpec,
    BrainLeaseToken, DEFAULT_BRAIN_RATE_LIMIT_PER_MIN, MAX_BRAIN_ALLOWED_MODELS,
    MAX_BRAIN_AUDIT_ENTRIES, MAX_BRAIN_LEASE_CALLS, MAX_BRAIN_LEASE_TTL_SECS, MAX_BRAIN_LEASES,
    MAX_BRAIN_RATE_LIMIT_PER_MIN,
};
use super::sync::BrainSyncStore;
use super::{BrainError, hex_encode_32};

/// Stateful lease & host-only upstream secret manager for `sovereign.brain.v1`.
#[derive(Debug, Default)]
pub struct BrainLeaseManager {
    pub(crate) leases: Vec<BrainLeaseRecord>,
    pub(crate) api_slots: Vec<UpstreamSecretSlot>,
    pub(crate) audit_log: Vec<BrainLeaseAuditEntry>,
    next_seq: u64,
    pub(crate) high_water_ms: u64,
}

impl BrainLeaseManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_api_slot(&mut self, slot: UpstreamSecretSlot) {
        if let Some(existing) = self
            .api_slots
            .iter_mut()
            .find(|s| s.slot_id == slot.slot_id)
        {
            *existing = slot;
        } else {
            self.api_slots.push(slot);
        }
    }

    pub fn get_api_slot(&self, slot_id: &str) -> Option<&UpstreamSecretSlot> {
        self.api_slots.iter().find(|s| s.slot_id == slot_id)
    }

    pub fn audit_entries(&self) -> &[BrainLeaseAuditEntry] {
        &self.audit_log
    }

    pub fn counts(&self) -> (usize, usize) {
        let active = self.leases.iter().filter(|l| !l.revoked).count();
        (active, self.leases.len().saturating_sub(active))
    }

    pub(crate) fn record_audit(
        &mut self,
        lease_id: &str,
        action: &'static str,
        detail: String,
        at_ms: u64,
    ) {
        if self.audit_log.len() >= MAX_BRAIN_AUDIT_ENTRIES {
            self.audit_log.remove(0);
        }
        self.audit_log.push(BrainLeaseAuditEntry {
            lease_id: lease_id.to_string(),
            action,
            detail,
            at_ms,
        });
    }

    #[inline(never)]
    pub fn issue_lease_at(
        &mut self,
        spec: BrainLeaseSpec,
        actor: &Actor,
        sync_store: &BrainSyncStore,
        now_ms: u64,
    ) -> Result<BrainLeaseIssueOutcome, BrainError> {
        if !actor.is_human() {
            return Err(BrainError::HumanOnly("brain.lease.issue"));
        }
        if now_ms < self.high_water_ms {
            return Err(BrainError::ClockRollbackDetected);
        }
        self.high_water_ms = now_ms;
        validate_strict_brain_slug("subject_id", &spec.subject_id)?;
        if spec.max_calls == 0 || spec.max_calls > MAX_BRAIN_LEASE_CALLS {
            return Err(BrainError::InvalidArgument("max_calls"));
        }
        if spec.ttl_secs == 0 || spec.ttl_secs > MAX_BRAIN_LEASE_TTL_SECS {
            return Err(BrainError::InvalidArgument("ttl_secs"));
        }
        let rate_limit = spec
            .rate_limit_per_min
            .unwrap_or(DEFAULT_BRAIN_RATE_LIMIT_PER_MIN);
        if rate_limit == 0 || rate_limit > MAX_BRAIN_RATE_LIMIT_PER_MIN {
            return Err(BrainError::InvalidArgument("rate_limit_per_min"));
        }
        for (field, val, check_revoked) in [
            ("device_id", &spec.device_id, true),
            ("parent_device_id", &spec.parent_device_id, true),
            ("circle_id", &spec.circle_id, false),
            ("api_slot_id", &spec.api_slot_id, false),
        ] {
            if let Some(id) = val {
                validate_strict_brain_slug(field, id)?;
                if check_revoked && sync_store.is_device_revoked(id) {
                    return Err(BrainError::DeviceRevoked(sync_store.sync_epoch()));
                }
            }
        }

        let (pure_no_tools, zero_key_only) = resolve_lease_flags(&spec, sync_store)?;
        let allowed_models = sanitize_models(&spec.allowed_models, spec.kind)?;
        let allowed_targets =
            if spec.kind == BrainLeaseKind::PrivateBotBridge || !spec.allowed_targets.is_empty() {
                validate_allowed_targets(&spec.allowed_targets)?
            } else {
                Vec::new()
            };
        if self.leases.len() >= MAX_BRAIN_LEASES {
            let mut idx = 0usize;
            while let Some(rec) = self.leases.get(idx) {
                let dead = rec.revoked
                    || now_ms >= rec.expires_at_ms
                    || rec
                        .device_id
                        .as_deref()
                        .is_some_and(|d| sync_store.is_device_revoked(d))
                    || rec
                        .parent_device_id
                        .as_deref()
                        .is_some_and(|p| sync_store.is_device_revoked(p));
                if dead {
                    self.leases.swap_remove(idx);
                } else {
                    idx += 1;
                }
            }
            if self.leases.len() >= MAX_BRAIN_LEASES {
                return Err(BrainError::CapacityExceeded("leases"));
            }
        }

        let mut entropy = [0u8; 32];
        getrandom::fill(&mut entropy).map_err(|_| BrainError::RngFailure)?;
        let mut raw_token = String::with_capacity(70);
        raw_token.push_str("flxbl_");
        raw_token.push_str(&hex_encode_32(&entropy));
        entropy.zeroize();
        let token_verifier = BrainLeaseToken::derive_verifier(&raw_token);
        let token_fingerprint = BrainLeaseToken::derive_fingerprint_hex(&raw_token);

        self.next_seq = self.next_seq.saturating_add(1);
        let mut lease_id = String::with_capacity(24);
        lease_id.push_str("bl-");
        lease_id.push_str(&self.next_seq.to_string());
        lease_id.push('-');
        lease_id.push_str(&token_fingerprint[..8]);
        let expires_at_ms = now_ms.saturating_add(spec.ttl_secs.saturating_mul(1_000));

        let rec = BrainLeaseRecord {
            lease_id: lease_id.clone(),
            kind: spec.kind,
            subject_id: spec.subject_id,
            device_id: spec.device_id,
            parent_device_id: spec.parent_device_id,
            circle_id: spec.circle_id,
            api_slot_id: spec.api_slot_id,
            allowed_models,
            allowed_targets,
            pure_inference_no_tools: pure_no_tools,
            zero_key_only,
            max_calls: spec.max_calls,
            calls_used: 0,
            rate_limit_per_min: rate_limit,
            rate_window_start_ms: now_ms,
            rate_window_count: 0,
            issued_at_ms: now_ms,
            expires_at_ms,
            last_seen_ms: now_ms,
            issued_epoch: sync_store.sync_epoch(),
            revoked: false,
            revoke_reason: None,
            token_fingerprint,
            token_verifier,
        };
        let view = rec.to_view();
        self.leases.push(rec);
        self.record_audit(&lease_id, "issue", spec.kind.as_str().to_string(), now_ms);
        Ok(BrainLeaseIssueOutcome {
            lease: view,
            token: BrainLeaseToken::from_raw(raw_token),
        })
    }
}

fn resolve_lease_flags(
    spec: &BrainLeaseSpec,
    sync_store: &BrainSyncStore,
) -> Result<(bool, bool), BrainError> {
    if spec.kind != BrainLeaseKind::OwnDeviceProxy && spec.pure_inference_no_tools == Some(false) {
        return Err(BrainError::SandboxToolEscalationDenied);
    }
    match spec.kind {
        BrainLeaseKind::PureInferenceSandbox
        | BrainLeaseKind::ZeroKeyApiProxy
        | BrainLeaseKind::PrivateBotBridge => Ok((true, true)),
        BrainLeaseKind::WearableRelay => {
            let wid = spec
                .device_id
                .as_deref()
                .ok_or(BrainError::InvalidArgument("device_id"))?;
            let pid = spec
                .parent_device_id
                .as_deref()
                .ok_or(BrainError::InvalidArgument("parent_device_id"))?;
            sync_store.verify_wearable_parent_active(wid, pid)?;
            Ok((true, true))
        }
        BrainLeaseKind::OwnDeviceProxy => {
            Ok((spec.pure_inference_no_tools.unwrap_or(false), false))
        }
    }
}

fn sanitize_models(raw: &[String], kind: BrainLeaseKind) -> Result<Vec<String>, BrainError> {
    let require_non_empty = matches!(
        kind,
        BrainLeaseKind::PureInferenceSandbox | BrainLeaseKind::ZeroKeyApiProxy
    );
    if require_non_empty && raw.is_empty() {
        return Err(BrainError::InvalidArgument("allowed_models"));
    }
    if raw.len() > MAX_BRAIN_ALLOWED_MODELS {
        return Err(BrainError::CapacityExceeded("allowed_models"));
    }
    let mut out = Vec::with_capacity(raw.len());
    for m in raw {
        validate_trimmed_non_empty("allowed_models", m, 128)?;
        if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(m)) {
            out.push(m.clone());
        }
    }
    compact_sort(&mut out);
    Ok(out)
}
