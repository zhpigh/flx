use crate::anti_drift::ObservedEnvelope;
use crate::common::{MessageOrigin, PlaneId};
use crate::error::ProtoError;
use crate::sensory::PrivacyClass;
use crate::strict_json::validate_no_duplicate_keys;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Authoritative protocol identifier for local identity, capability grants, preemption, and approvals.
pub const IDENTITY_PROTOCOL: &str = "sovereign.identity.v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalIdentity {
    pub node_id: String,
    pub display_name: String,
    pub public_key_hex: String,
    pub created_at_mono_ns: u64,
    pub hardware_attested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityGrant {
    pub grant_id: String,
    pub grantee_plane: PlaneId,
    pub capabilities: Vec<String>,
    pub privacy_ceiling: PrivacyClass,
    pub expires_at_mono_ns: u64,
    pub requires_local_confirm: bool,
}

/// Hardware-level trigger for a 0ms human preemption interrupt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreemptionTrigger {
    MouseMove,
    MouseClick,
    KeyPress,
    VoiceBargeIn,
    HardwareEmergencyStop,
}

/// Immediate 0ms human preemption event (mouse/key/barge-in interrupt).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HumanPreemptionEvent {
    pub event_id: String,
    pub trigger: PreemptionTrigger,
    pub latency_ns: u64,
    pub preempted_action_id: Option<String>,
    pub t_mono_ns: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub approval_id: String,
    pub action_summary: String,
    pub requesting_plane: PlaneId,
    pub observed_envelope: ObservedEnvelope,
    pub expires_at_mono_ns: u64,
}

/// Outcome of an approval flow.
///
/// **HARD SECURITY RED LINE**: [`ApprovalDecision::Approved`] is ONLY valid when
/// `origin == MessageOrigin::LocalHardware`. Any `RemotePeer` or `LocalUds` origin
/// attempting `Approved` is rejected with [`ProtoError::RemoteConfirmForbidden`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ApprovalDecision {
    Approved {
        approval_id: String,
        confirm: bool,
        hardware_token: String,
        decided_at_mono_ns: u64,
    },
    Denied {
        approval_id: String,
        reason: String,
        decided_at_mono_ns: u64,
    },
    Expired {
        approval_id: String,
        decided_at_mono_ns: u64,
    },
}

/// Payload variants of `sovereign.identity.v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum IdentityMessage {
    #[serde(rename = "identity.local_identity")]
    LocalIdentity(LocalIdentity),
    #[serde(rename = "identity.capability_grant")]
    CapabilityGrant(CapabilityGrant),
    #[serde(rename = "identity.human_preemption")]
    HumanPreemption(HumanPreemptionEvent),
    #[serde(rename = "identity.approval_request")]
    ApprovalRequest(ApprovalRequest),
    #[serde(rename = "identity.approval_decision")]
    ApprovalDecision(ApprovalDecision),
}

impl IdentityMessage {
    pub fn validate(&self, origin: MessageOrigin) -> Result<(), ProtoError> {
        match self {
            Self::LocalIdentity(id) => {
                if id.node_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("node_id"));
                }
                if id.display_name.trim().is_empty() {
                    return Err(ProtoError::EmptyField("display_name"));
                }
                hex::decode(&id.public_key_hex).map_err(|e| ProtoError::InvalidHex {
                    field: "public_key_hex",
                    reason: e.to_string(),
                })?;
                Ok(())
            }
            Self::CapabilityGrant(grant) => {
                if grant.grant_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("grant_id"));
                }
                if grant.capabilities.is_empty() {
                    return Err(ProtoError::EmptyField("capabilities"));
                }
                Ok(())
            }
            Self::HumanPreemption(evt) => {
                if evt.event_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("event_id"));
                }
                Ok(())
            }
            Self::ApprovalRequest(req) => {
                if req.approval_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("approval_id"));
                }
                if req.action_summary.trim().is_empty() {
                    return Err(ProtoError::EmptyField("action_summary"));
                }
                if req.observed_envelope.frame_hash.trim().is_empty() {
                    return Err(ProtoError::EmptyField("observed_envelope.frame_hash"));
                }
                Ok(())
            }
            Self::ApprovalDecision(decision) => match decision {
                ApprovalDecision::Approved {
                    approval_id,
                    confirm,
                    hardware_token,
                    ..
                } => {
                    if !origin.allows_local_confirm() {
                        return Err(ProtoError::RemoteConfirmForbidden {
                            reason: format!(
                                "ApprovalDecision::Approved requires origin=local_hardware, got {origin:?}"
                            ),
                        });
                    }
                    if !*confirm {
                        return Err(ProtoError::InvalidApprovalDecision(
                            "ApprovalDecision::Approved must carry confirm=true".to_string(),
                        ));
                    }
                    if approval_id.trim().is_empty() {
                        return Err(ProtoError::EmptyField("approval_id"));
                    }
                    if hardware_token.trim().is_empty() {
                        return Err(ProtoError::EmptyField("hardware_token"));
                    }
                    Ok(())
                }
                ApprovalDecision::Denied {
                    approval_id,
                    reason,
                    ..
                } => {
                    if approval_id.trim().is_empty() {
                        return Err(ProtoError::EmptyField("approval_id"));
                    }
                    if reason.trim().is_empty() {
                        return Err(ProtoError::EmptyField("reason"));
                    }
                    Ok(())
                }
                ApprovalDecision::Expired { approval_id, .. } => {
                    if approval_id.trim().is_empty() {
                        return Err(ProtoError::EmptyField("approval_id"));
                    }
                    Ok(())
                }
            },
        }
    }
}

/// Unified `sovereign.identity.v1` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityEnvelope {
    pub protocol: String,
    pub session_id: String,
    pub seq: u64,
    pub t_mono_ns: u64,
    pub origin: MessageOrigin,
    pub source_plane: PlaneId,
    pub target_plane: PlaneId,
    pub payload: IdentityMessage,
}

impl IdentityEnvelope {
    pub fn new(
        session_id: impl Into<String>,
        seq: u64,
        t_mono_ns: u64,
        origin: MessageOrigin,
        source_plane: PlaneId,
        target_plane: PlaneId,
        payload: IdentityMessage,
    ) -> Self {
        Self {
            protocol: IDENTITY_PROTOCOL.to_string(),
            session_id: session_id.into(),
            seq,
            t_mono_ns,
            origin,
            source_plane,
            target_plane,
            payload,
        }
    }

    pub fn validate(&self) -> Result<(), ProtoError> {
        if self.protocol != IDENTITY_PROTOCOL {
            return Err(ProtoError::InvalidProtocolVersion {
                expected: IDENTITY_PROTOCOL,
                actual: self.protocol.clone(),
            });
        }
        if self.session_id.trim().is_empty() {
            return Err(ProtoError::EmptyField("session_id"));
        }
        self.payload.validate(self.origin)
    }
}

/// Raw JSON wire guard enforcing the HARD SECURITY RED LINE before typed deserialization.
///
/// For ALL origins where `!origin.allows_local_confirm()` ([`MessageOrigin::RemotePeer`] AND
/// [`MessageOrigin::LocalUds`]), recursively scans the entire JSON tree and hard-rejects:
/// - any `"confirm": true` (or string `"true"`)
/// - any `"confirmed": true` (or string `"true"`)
/// - any `"safety.confirm_local"` (or `"safety_confirm_local"`) key or string value anywhere in the tree.
pub fn validate_wire_json(origin: MessageOrigin, raw: &str) -> Result<Value, ProtoError> {
    // RSI #31 Defense 4: Reject duplicate object keys BEFORE serde_json deduplicates them!
    validate_no_duplicate_keys(raw)?;
    let parsed: Value =
        serde_json::from_str(raw).map_err(|e| ProtoError::InvalidJson(e.to_string()))?;

    if origin.allows_local_confirm() {
        Ok(parsed)
    } else {
        scan_json_forbidden(&parsed, "$", true)?;
        Ok(parsed)
    }
}

fn is_truthy_confirm_value(v: &Value) -> bool {
    match v {
        Value::Bool(true) => true,
        Value::String(s) => s.trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn is_confirm_local_marker(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    lower == "safety.confirm_local" || lower == "safety_confirm_local"
}

fn scan_json_forbidden(
    value: &Value,
    path: &str,
    reject_confirm_fields: bool,
) -> Result<(), ProtoError> {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let child_path = format!("{path}.{k}");
                if is_confirm_local_marker(k) {
                    return Err(ProtoError::RemoteConfirmForbidden {
                        reason: format!("forbidden key {k:?} at {child_path}"),
                    });
                }
                if reject_confirm_fields {
                    let k_lower = k.to_ascii_lowercase();
                    if (k_lower == "confirm" || k_lower == "confirmed")
                        && is_truthy_confirm_value(v)
                    {
                        return Err(ProtoError::RemoteConfirmForbidden {
                            reason: format!("forbidden remote {k}=true at {child_path}"),
                        });
                    }
                }
                scan_json_forbidden(v, &child_path, reject_confirm_fields)?;
            }
        }
        Value::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                let child_path = format!("{path}[{idx}]");
                scan_json_forbidden(item, &child_path, reject_confirm_fields)?;
            }
        }
        Value::String(s) => {
            if is_confirm_local_marker(s) {
                return Err(ProtoError::RemoteConfirmForbidden {
                    reason: format!("forbidden marker {s:?} at {path}"),
                });
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_guard_rejects_remote_confirm_anywhere_in_tree() {
        let cases = [
            r#"{"confirm": true}"#,
            r#"{"nested": {"deep": [{"confirmed": true}]}}"#,
            r#"{"payload": {"type": "safety.confirm_local", "approval_id": "apr-1"}}"#,
            r#"{"payload": {"confirm": "true"}}"#,
        ];

        for origin in [MessageOrigin::RemotePeer, MessageOrigin::LocalUds] {
            for raw in cases {
                let err = validate_wire_json(origin, raw).unwrap_err();
                assert_eq!(
                    err.code(),
                    "REMOTE_CONFIRM_FORBIDDEN",
                    "origin={origin:?}, payload={raw}"
                );
            }
        }

        // LocalHardware is permitted to carry confirm=true and safety.confirm_local.
        for raw in cases {
            assert!(
                validate_wire_json(MessageOrigin::LocalHardware, raw).is_ok(),
                "local hardware should allow {raw}"
            );
        }

        // Non-hardware origins with confirm=false are allowed by wire guard.
        for origin in [MessageOrigin::RemotePeer, MessageOrigin::LocalUds] {
            assert!(validate_wire_json(origin, r#"{"confirm": false}"#).is_ok());
        }
    }

    #[test]
    fn approval_decision_approved_requires_local_hardware() {
        let approved = IdentityMessage::ApprovalDecision(ApprovalDecision::Approved {
            approval_id: "apr-1".to_string(),
            confirm: true,
            hardware_token: "hw-enclave-sig".to_string(),
            decided_at_mono_ns: 2_000,
        });

        let ok_env = IdentityEnvelope::new(
            "sess-1",
            1,
            2_000,
            MessageOrigin::LocalHardware,
            PlaneId::Jvs,
            PlaneId::Jvs,
            approved.clone(),
        );
        assert!(ok_env.validate().is_ok());

        for origin in [MessageOrigin::RemotePeer, MessageOrigin::LocalUds] {
            let bad = IdentityEnvelope::new(
                "sess-1",
                2,
                2_001,
                origin,
                PlaneId::Flx,
                PlaneId::Jvs,
                approved.clone(),
            );
            assert_eq!(
                bad.validate().unwrap_err().code(),
                "REMOTE_CONFIRM_FORBIDDEN"
            );
        }
    }
}
