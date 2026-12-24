use crate::anti_drift::ObservedEnvelope;
use crate::common::{MessageOrigin, PlaneId};
use crate::error::ProtoError;
use crate::sensory::SpatialAnchor;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Authoritative protocol identifier for the live perception/execution/projection channel.
pub const LIVE_PROTOCOL: &str = "sovereign.live.v1";

/// Input gesture/event carried inside [`LiveMessage::ActionInput`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action_kind", rename_all = "snake_case")]
pub enum InputActionKind {
    Click { x: f64, y: f64, button: String },
    KeyPress { key: String, modifiers: Vec<String> },
    TypeText { text: String },
    Scroll { dx: f64, dy: f64 },
}

/// 2D point on a projected ink stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InkPoint {
    pub x: f64,
    pub y: f64,
    pub pressure: f32,
}

/// Stroke vector projected by [`LiveMessage::ProjectInk`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InkStroke {
    pub color_rgba: String,
    pub width_px: f32,
    pub points: Vec<InkPoint>,
}

/// All 13 message variants of `sovereign.live.v1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum LiveMessage {
    // --- Uplink perception ---
    #[serde(rename = "media.video_h264")]
    MediaVideoH264 {
        width: u32,
        height: u32,
        fps: u16,
        keyframe: bool,
        nal_hex: String,
        frame_hash: String,
        pts_ns: u64,
    },

    #[serde(rename = "media.audio_opus")]
    MediaAudioOpus {
        sample_rate_hz: u32,
        channels: u8,
        frame_ms: u16,
        opus_hex: String,
        vad_active: bool,
    },

    #[serde(rename = "context.ax_snapshot")]
    ContextAxSnapshot {
        foreground_app: String,
        window_id: u64,
        window_title: String,
        focused_role: Option<String>,
        focused_title: Option<String>,
        is_secure_field: bool,
        tree_summary: Value,
    },

    #[serde(rename = "context.privacy_mask")]
    ContextPrivacyMask {
        active: bool,
        video_blackout: bool,
        audio_mute: bool,
        reason: String,
        foreground_app: String,
    },

    // --- Execution control ---
    #[serde(rename = "action.input")]
    ActionInput {
        action_id: String,
        kind: InputActionKind,
        observed_envelope: ObservedEnvelope,
        client_monotonic_ns: u64,
    },

    #[serde(rename = "action.verify_result")]
    ActionVerifyResult {
        action_id: String,
        accepted: bool,
        drift_code: Option<String>,
        post_frame_hash: Option<String>,
        verified_at_mono_ns: u64,
    },

    #[serde(rename = "safety.confirm_local")]
    SafetyConfirmLocal {
        approval_id: String,
        confirm: bool,
        hardware_token: String,
        confirmed_at_mono_ns: u64,
    },

    #[serde(rename = "safety.release_all")]
    SafetyReleaseAll {
        reason: String,
        triggered_by: String,
    },

    // --- Downlink projection (ALL enforce window_sharing_none == true) ---
    #[serde(rename = "project.ink")]
    ProjectInk {
        overlay_id: String,
        strokes: Vec<InkStroke>,
        ttl_ms: u32,
        window_sharing_none: bool,
    },

    #[serde(rename = "project.card_stream")]
    ProjectCardStream {
        card_id: String,
        title: String,
        markdown_chunk: String,
        is_final: bool,
        anchor: SpatialAnchor,
        window_sharing_none: bool,
    },

    #[serde(rename = "project.video_pip")]
    ProjectVideoPip {
        stream_id: String,
        anchor: SpatialAnchor,
        muted: bool,
        window_sharing_none: bool,
    },

    #[serde(rename = "project.promote_to_window")]
    ProjectPromoteToWindow {
        source_overlay_id: String,
        title: String,
        width: u32,
        height: u32,
        window_sharing_none: bool,
    },

    #[serde(rename = "project.clear")]
    ProjectClear {
        overlay_id: Option<String>,
        reason: String,
        window_sharing_none: bool,
    },
}

impl LiveMessage {
    /// Validates payload-level and origin-coupled security invariants.
    pub fn validate(&self, origin: MessageOrigin) -> Result<(), ProtoError> {
        match self {
            Self::MediaVideoH264 {
                nal_hex,
                frame_hash,
                ..
            } => {
                if frame_hash.trim().is_empty() {
                    return Err(ProtoError::EmptyField("frame_hash"));
                }
                hex::decode(nal_hex).map_err(|e| ProtoError::InvalidHex {
                    field: "nal_hex",
                    reason: e.to_string(),
                })?;
                Ok(())
            }
            Self::MediaAudioOpus { opus_hex, .. } => {
                hex::decode(opus_hex).map_err(|e| ProtoError::InvalidHex {
                    field: "opus_hex",
                    reason: e.to_string(),
                })?;
                Ok(())
            }
            Self::ContextAxSnapshot { foreground_app, .. } => {
                if foreground_app.trim().is_empty() {
                    return Err(ProtoError::EmptyField("foreground_app"));
                }
                Ok(())
            }
            Self::ContextPrivacyMask {
                active,
                video_blackout,
                audio_mute,
                ..
            } => {
                if *active && (!*video_blackout || !*audio_mute) {
                    return Err(ProtoError::IncompletePrivacyMask);
                }
                Ok(())
            }
            Self::ActionInput {
                action_id,
                observed_envelope,
                ..
            } => {
                if action_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("action_id"));
                }
                if observed_envelope.frame_hash.trim().is_empty() {
                    return Err(ProtoError::EmptyField("observed_envelope.frame_hash"));
                }
                if observed_envelope.foreground_app.trim().is_empty() {
                    return Err(ProtoError::EmptyField("observed_envelope.foreground_app"));
                }
                Ok(())
            }
            Self::ActionVerifyResult { action_id, .. } => {
                if action_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("action_id"));
                }
                Ok(())
            }
            Self::SafetyConfirmLocal {
                approval_id,
                hardware_token,
                ..
            } => {
                if !origin.allows_local_confirm() {
                    return Err(ProtoError::RemoteConfirmForbidden {
                        reason: format!(
                            "safety.confirm_local requires origin=local_hardware, got {origin:?}"
                        ),
                    });
                }
                if approval_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("approval_id"));
                }
                if hardware_token.trim().is_empty() {
                    return Err(ProtoError::EmptyField("hardware_token"));
                }
                Ok(())
            }
            Self::SafetyReleaseAll { reason, .. } => {
                if reason.trim().is_empty() {
                    return Err(ProtoError::EmptyField("reason"));
                }
                Ok(())
            }
            Self::ProjectInk {
                overlay_id,
                window_sharing_none,
                ..
            } => {
                if !*window_sharing_none {
                    return Err(ProtoError::WindowSharingNoneRequired);
                }
                if overlay_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("overlay_id"));
                }
                Ok(())
            }
            Self::ProjectCardStream {
                card_id,
                anchor,
                window_sharing_none,
                ..
            } => {
                if !*window_sharing_none {
                    return Err(ProtoError::WindowSharingNoneRequired);
                }
                if card_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("card_id"));
                }
                anchor.validate()?;
                Ok(())
            }
            Self::ProjectVideoPip {
                stream_id,
                anchor,
                window_sharing_none,
                ..
            } => {
                if !*window_sharing_none {
                    return Err(ProtoError::WindowSharingNoneRequired);
                }
                if stream_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("stream_id"));
                }
                anchor.validate()?;
                Ok(())
            }
            Self::ProjectPromoteToWindow {
                source_overlay_id,
                window_sharing_none,
                ..
            } => {
                if !*window_sharing_none {
                    return Err(ProtoError::WindowSharingNoneRequired);
                }
                if source_overlay_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("source_overlay_id"));
                }
                Ok(())
            }
            Self::ProjectClear {
                window_sharing_none,
                ..
            } => {
                if !*window_sharing_none {
                    return Err(ProtoError::WindowSharingNoneRequired);
                }
                Ok(())
            }
        }
    }
}

/// Unified `sovereign.live.v1` envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveEnvelope {
    pub protocol: String,
    pub session_id: String,
    pub seq: u64,
    pub t_mono_ns: u64,
    pub origin: MessageOrigin,
    pub source_plane: PlaneId,
    pub target_plane: PlaneId,
    pub payload: LiveMessage,
}

impl LiveEnvelope {
    pub fn new(
        session_id: impl Into<String>,
        seq: u64,
        t_mono_ns: u64,
        origin: MessageOrigin,
        source_plane: PlaneId,
        target_plane: PlaneId,
        payload: LiveMessage,
    ) -> Self {
        Self {
            protocol: LIVE_PROTOCOL.to_string(),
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
        if self.protocol != LIVE_PROTOCOL {
            return Err(ProtoError::InvalidProtocolVersion {
                expected: LIVE_PROTOCOL,
                actual: self.protocol.clone(),
            });
        }
        if self.session_id.trim().is_empty() {
            return Err(ProtoError::EmptyField("session_id"));
        }
        self.payload.validate(self.origin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safety_confirm_local_requires_local_hardware_origin() {
        let payload = LiveMessage::SafetyConfirmLocal {
            approval_id: "apr-001".to_string(),
            confirm: true,
            hardware_token: "hw-touchid-99".to_string(),
            confirmed_at_mono_ns: 1_000,
        };

        let local_hw = LiveEnvelope::new(
            "sess-1",
            1,
            1_000,
            MessageOrigin::LocalHardware,
            PlaneId::Jvs,
            PlaneId::Jvs,
            payload.clone(),
        );
        assert!(local_hw.validate().is_ok());

        for forbidden_origin in [MessageOrigin::RemotePeer, MessageOrigin::LocalUds] {
            let env = LiveEnvelope::new(
                "sess-1",
                2,
                1_001,
                forbidden_origin,
                PlaneId::Flx,
                PlaneId::Jvs,
                payload.clone(),
            );
            assert_eq!(
                env.validate().unwrap_err().code(),
                "REMOTE_CONFIRM_FORBIDDEN"
            );
        }
    }

    #[test]
    fn all_projections_reject_window_sharing_none_false() {
        let bad_projections = [
            LiveMessage::ProjectInk {
                overlay_id: "ov-1".to_string(),
                strokes: vec![],
                ttl_ms: 1000,
                window_sharing_none: false,
            },
            LiveMessage::ProjectCardStream {
                card_id: "card-1".to_string(),
                title: "Hint".to_string(),
                markdown_chunk: "hi".to_string(),
                is_final: true,
                anchor: SpatialAnchor::None,
                window_sharing_none: false,
            },
            LiveMessage::ProjectVideoPip {
                stream_id: "pip-1".to_string(),
                anchor: SpatialAnchor::None,
                muted: true,
                window_sharing_none: false,
            },
            LiveMessage::ProjectPromoteToWindow {
                source_overlay_id: "ov-1".to_string(),
                title: "Promoted".to_string(),
                width: 640,
                height: 480,
                window_sharing_none: false,
            },
            LiveMessage::ProjectClear {
                overlay_id: None,
                reason: "done".to_string(),
                window_sharing_none: false,
            },
        ];

        for msg in bad_projections {
            let env = LiveEnvelope::new(
                "sess-1",
                1,
                1_000,
                MessageOrigin::LocalUds,
                PlaneId::Sen,
                PlaneId::Jvs,
                msg,
            );
            assert_eq!(
                env.validate().unwrap_err().code(),
                "WINDOW_SHARING_NONE_REQUIRED"
            );
        }
    }
}
