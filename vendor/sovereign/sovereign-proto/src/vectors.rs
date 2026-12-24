use crate::anti_drift::ObservedEnvelope;
use crate::common::{MessageOrigin, PlaneId};
use crate::feedback::{
    FeedbackDiagnostics, FeedbackDraft, FeedbackEnv, FeedbackEnvelope, FeedbackKind,
    FeedbackReport, FeedbackSource, SanitizedContextSnapshot, SubmissionChannel,
    DEFAULT_ANONYMOUS_RELAY_URL, DEFAULT_FEEDBACK_EMAIL, DEFAULT_FRICTION_RING_CAPACITY,
    DEFAULT_GITHUB_REPO, FEEDBACK_PROTOCOL, MAX_ANONYMOUS_PAYLOAD_BYTES, MAX_CRASH_NOTICE_BYTES,
    MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN, MAX_RECENT_EVENTS, MAX_REPRO_STEPS,
    MAX_STACK_SUMMARY_CHARS, MAX_SUMMARY_CHARS,
};
use crate::identity::{
    ApprovalDecision, ApprovalRequest, CapabilityGrant, HumanPreemptionEvent, IdentityEnvelope,
    IdentityMessage, LocalIdentity, PreemptionTrigger, IDENTITY_PROTOCOL,
};
use crate::live::{InkPoint, InkStroke, InputActionKind, LiveEnvelope, LiveMessage, LIVE_PROTOCOL};
use crate::redactor::SensitiveContext;
use crate::sensory::{ModalityUri, PrivacyClass, SensoryEnvelope, SpatialAnchor};
use crate::transfer::{
    compute_sha256_hex, TransferAck, TransferChunk, TransferComplete, TransferEnvelope,
    TransferManifest, TransferMessage, TransferResume, TRANSFER_PROTOCOL,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Deterministic vector file names committed under `contracts/vectors/`.
pub const VECTOR_FILES: &[&str] = &[
    "live.v1.json",
    "transfer.v1.json",
    "feedback.v1.json",
    "identity.v1.json",
    "sensory-envelope.json",
    "security-rejections.json",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedVector<T> {
    pub name: String,
    pub description: String,
    pub envelope: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProtocolVectorSuite<T> {
    pub protocol: String,
    pub vectors: Vec<NamedVector<T>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackRedactionVector {
    pub name: String,
    pub known_terms: Vec<String>,
    pub max_chars: usize,
    pub raw_input: String,
    pub expected_sanitized: String,
    pub expected_min_redactions: usize,
    pub forbidden_substrings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackThreeRouteAnchor {
    pub draft: FeedbackDraft,
    pub expected_schema: String,
    pub expected_id_prefix: String,
    pub expected_id_len: usize,
    pub expected_github_issue_prefix: String,
    pub expected_github_discussion_prefix: String,
    pub expected_mailto_prefix: String,
    pub expected_markdown_sections: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackParitySuite {
    pub schema_version: String,
    pub constants: Value,
    pub three_route_anchor: FeedbackThreeRouteAnchor,
    pub redaction_vectors: Vec<FeedbackRedactionVector>,
    pub canonical_sources: Vec<FeedbackSource>,
    pub canonical_channels: Vec<SubmissionChannel>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackVectorSuite {
    pub protocol: String,
    pub vectors: Vec<NamedVector<FeedbackEnvelope>>,
    pub parity_v1: FeedbackParitySuite,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensoryVectorCase {
    pub name: String,
    pub description: String,
    pub expected_allows_remote_egress: bool,
    pub envelope: SensoryEnvelope,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensoryVectorSuite {
    pub schema: String,
    pub vectors: Vec<SensoryVectorCase>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SecurityRejectionCase {
    WireJsonReject {
        name: String,
        description: String,
        origin: MessageOrigin,
        raw_json: String,
        expected_error_code: String,
    },
    LiveEnvelopeReject {
        name: String,
        description: String,
        envelope: LiveEnvelope,
        expected_error_code: String,
    },
    IdentityEnvelopeReject {
        name: String,
        description: String,
        envelope: IdentityEnvelope,
        expected_error_code: String,
    },
    TransferEnvelopeReject {
        name: String,
        description: String,
        envelope: TransferEnvelope,
        expected_error_code: String,
    },
    SensoryEgressReject {
        name: String,
        description: String,
        envelope: SensoryEnvelope,
        is_remote: bool,
        expected_error_code: String,
    },
    FailClosedRedaction {
        name: String,
        description: String,
        context: SensitiveContext,
        raw_text: String,
        expected_privacy_mask: bool,
        expected_video_blackout: bool,
        expected_audio_mute: bool,
        forbidden_substrings: Vec<String>,
    },
    AntiDriftReject {
        name: String,
        description: String,
        approved: ObservedEnvelope,
        live: ObservedEnvelope,
        max_age_ms: u64,
        expected_error_code: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecurityRejectionSuite {
    pub schema: String,
    pub cases: Vec<SecurityRejectionCase>,
}

fn sample_observed_envelope() -> ObservedEnvelope {
    ObservedEnvelope {
        frame_hash: "e3b0c44298fc1c149afbf4c8996fb924".to_string(),
        foreground_app: "com.apple.TextEdit".to_string(),
        window_id: 4201,
        focused_ax_role: Some("AXTextArea".to_string()),
        focused_ax_title: Some("Draft.md".to_string()),
        is_secure_field: false,
        captured_at_mono_ns: 1_700_000_000_000,
    }
}

pub fn build_live_vectors() -> ProtocolVectorSuite<LiveEnvelope> {
    let obs = sample_observed_envelope();
    let anchor = SpatialAnchor::WindowRelative {
        window_id: 4201,
        x: 120.0,
        y: 80.0,
        width: 360.0,
        height: 180.0,
    };

    ProtocolVectorSuite {
        protocol: LIVE_PROTOCOL.to_string(),
        vectors: vec![
            NamedVector {
                name: "media_video_h264".to_string(),
                description: "Uplink H.264 keyframe perception frame".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    1,
                    1_700_000_000_100,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Sen,
                    LiveMessage::MediaVideoH264 {
                        width: 1920,
                        height: 1080,
                        fps: 30,
                        keyframe: true,
                        nal_hex: "000000016742001e".to_string(),
                        frame_hash: obs.frame_hash.clone(),
                        pts_ns: 1_700_000_000_100,
                    },
                ),
            },
            NamedVector {
                name: "media_audio_opus".to_string(),
                description: "Uplink Opus 20ms voice frame".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    2,
                    1_700_000_000_200,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Sen,
                    LiveMessage::MediaAudioOpus {
                        sample_rate_hz: 48_000,
                        channels: 1,
                        frame_ms: 20,
                        opus_hex: "f8fffe".to_string(),
                        vad_active: true,
                    },
                ),
            },
            NamedVector {
                name: "context_ax_snapshot".to_string(),
                description: "Uplink accessibility context snapshot".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    3,
                    1_700_000_000_300,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Sen,
                    LiveMessage::ContextAxSnapshot {
                        foreground_app: "com.apple.TextEdit".to_string(),
                        window_id: 4201,
                        window_title: "Draft.md".to_string(),
                        focused_role: Some("AXTextArea".to_string()),
                        focused_title: Some("Draft.md".to_string()),
                        is_secure_field: false,
                        tree_summary: json!({"role": "AXWindow", "children": 3}),
                    },
                ),
            },
            NamedVector {
                name: "context_privacy_mask".to_string(),
                description: "Fail-Closed privacy mask engaging video blackout and audio mute"
                    .to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    4,
                    1_700_000_000_400,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Sen,
                    LiveMessage::ContextPrivacyMask {
                        active: true,
                        video_blackout: true,
                        audio_mute: true,
                        reason: "focused_ax_role:AXSecureTextField".to_string(),
                        foreground_app: "Safari".to_string(),
                    },
                ),
            },
            NamedVector {
                name: "action_input".to_string(),
                description: "Execution control input bound to observed_envelope and client clock"
                    .to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    5,
                    1_700_000_000_500,
                    MessageOrigin::LocalUds,
                    PlaneId::Ori,
                    PlaneId::Jvs,
                    LiveMessage::ActionInput {
                        action_id: "act-001".to_string(),
                        kind: InputActionKind::Click {
                            x: 640.0,
                            y: 360.0,
                            button: "left".to_string(),
                        },
                        observed_envelope: obs,
                        client_monotonic_ns: 1_700_000_000_490,
                    },
                ),
            },
            NamedVector {
                name: "action_verify_result".to_string(),
                description: "Post-approval anti-drift verification result".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    6,
                    1_700_000_000_600,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Ori,
                    LiveMessage::ActionVerifyResult {
                        action_id: "act-001".to_string(),
                        accepted: true,
                        drift_code: None,
                        post_frame_hash: Some("7f9c2ba4e88f827d616045507605853e".to_string()),
                        verified_at_mono_ns: 1_700_000_000_600,
                    },
                ),
            },
            NamedVector {
                name: "safety_confirm_local".to_string(),
                description: "Local hardware confirmation (strictly origin=local_hardware)"
                    .to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    7,
                    1_700_000_000_700,
                    MessageOrigin::LocalHardware,
                    PlaneId::Jvs,
                    PlaneId::Jvs,
                    LiveMessage::SafetyConfirmLocal {
                        approval_id: "apr-001".to_string(),
                        confirm: true,
                        hardware_token: "hw-secure-enclave-001".to_string(),
                        confirmed_at_mono_ns: 1_700_000_000_700,
                    },
                ),
            },
            NamedVector {
                name: "safety_release_all".to_string(),
                description: "Emergency release-all safety stop".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    8,
                    1_700_000_000_800,
                    MessageOrigin::LocalHardware,
                    PlaneId::Jvs,
                    PlaneId::Ori,
                    LiveMessage::SafetyReleaseAll {
                        reason: "human_preemption_key_esc".to_string(),
                        triggered_by: "local_keyboard".to_string(),
                    },
                ),
            },
            NamedVector {
                name: "project_ink".to_string(),
                description: "Downlink ink annotation with window_sharing_none=true".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    9,
                    1_700_000_000_900,
                    MessageOrigin::LocalUds,
                    PlaneId::Sen,
                    PlaneId::Jvs,
                    LiveMessage::ProjectInk {
                        overlay_id: "ov-ink-1".to_string(),
                        strokes: vec![InkStroke {
                            color_rgba: "#38BDF8CC".to_string(),
                            width_px: 2.5,
                            points: vec![
                                InkPoint {
                                    x: 100.0,
                                    y: 120.0,
                                    pressure: 0.75,
                                },
                                InkPoint {
                                    x: 220.0,
                                    y: 140.0,
                                    pressure: 0.85,
                                },
                            ],
                        }],
                        ttl_ms: 4000,
                        window_sharing_none: true,
                    },
                ),
            },
            NamedVector {
                name: "project_card_stream".to_string(),
                description: "Downlink streaming assistant card with window_sharing_none=true"
                    .to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    10,
                    1_700_000_001_000,
                    MessageOrigin::LocalUds,
                    PlaneId::Sen,
                    PlaneId::Jvs,
                    LiveMessage::ProjectCardStream {
                        card_id: "card-001".to_string(),
                        title: "Action Summary".to_string(),
                        markdown_chunk: "Ready to format Draft.md.".to_string(),
                        is_final: true,
                        anchor: anchor.clone(),
                        window_sharing_none: true,
                    },
                ),
            },
            NamedVector {
                name: "project_video_pip".to_string(),
                description: "Downlink PiP video overlay with window_sharing_none=true".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    11,
                    1_700_000_001_100,
                    MessageOrigin::LocalUds,
                    PlaneId::Sen,
                    PlaneId::Jvs,
                    LiveMessage::ProjectVideoPip {
                        stream_id: "pip-001".to_string(),
                        anchor,
                        muted: true,
                        window_sharing_none: true,
                    },
                ),
            },
            NamedVector {
                name: "project_promote_to_window".to_string(),
                description: "Promote overlay card into standalone non-shared window".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    12,
                    1_700_000_001_200,
                    MessageOrigin::LocalUds,
                    PlaneId::Sen,
                    PlaneId::Jvs,
                    LiveMessage::ProjectPromoteToWindow {
                        source_overlay_id: "card-001".to_string(),
                        title: "jvs Detail Window".to_string(),
                        width: 720,
                        height: 520,
                        window_sharing_none: true,
                    },
                ),
            },
            NamedVector {
                name: "project_clear".to_string(),
                description: "Clear active overlays with window_sharing_none=true".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-live-001",
                    13,
                    1_700_000_001_300,
                    MessageOrigin::LocalUds,
                    PlaneId::Sen,
                    PlaneId::Jvs,
                    LiveMessage::ProjectClear {
                        overlay_id: Some("ov-ink-1".to_string()),
                        reason: "task_completed".to_string(),
                        window_sharing_none: true,
                    },
                ),
            },
        ],
    }
}

pub fn build_transfer_vectors() -> ProtocolVectorSuite<TransferEnvelope> {
    let payload_bytes = b"sovereign-proto deterministic transfer chunk 0";
    let sha = compute_sha256_hex(payload_bytes);
    let chunk = TransferChunk::from_bytes("xfer-001", 0, 1, 0, payload_bytes);

    ProtocolVectorSuite {
        protocol: TRANSFER_PROTOCOL.to_string(),
        vectors: vec![
            NamedVector {
                name: "transfer_manifest".to_string(),
                description: "Manifest announcing verified single-chunk artifact".to_string(),
                envelope: TransferEnvelope::new(
                    "sess-xfer-001",
                    1,
                    1_700_000_010_000,
                    MessageOrigin::LocalUds,
                    PlaneId::Mgo,
                    PlaneId::Jvs,
                    TransferMessage::Manifest(TransferManifest {
                        transfer_id: "xfer-001".to_string(),
                        file_name: "report.txt".to_string(),
                        mime_type: "text/plain".to_string(),
                        total_bytes: payload_bytes.len() as u64,
                        chunk_size: 65_536,
                        total_chunks: 1,
                        sha256_hex: sha.clone(),
                        privacy_class: PrivacyClass::Standard,
                    }),
                ),
            },
            NamedVector {
                name: "transfer_chunk".to_string(),
                description: "Chunk 0 with matching SHA-256 checksum".to_string(),
                envelope: TransferEnvelope::new(
                    "sess-xfer-001",
                    2,
                    1_700_000_010_100,
                    MessageOrigin::LocalUds,
                    PlaneId::Mgo,
                    PlaneId::Jvs,
                    TransferMessage::Chunk(chunk),
                ),
            },
            NamedVector {
                name: "transfer_ack".to_string(),
                description: "Acknowledgement for verified chunk 0".to_string(),
                envelope: TransferEnvelope::new(
                    "sess-xfer-001",
                    3,
                    1_700_000_010_200,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Mgo,
                    TransferMessage::Ack(TransferAck {
                        transfer_id: "xfer-001".to_string(),
                        acked_chunk_index: 0,
                        verified: true,
                        next_expected_index: 1,
                    }),
                ),
            },
            NamedVector {
                name: "transfer_resume".to_string(),
                description: "Resume negotiation after interrupted multi-chunk stream".to_string(),
                envelope: TransferEnvelope::new(
                    "sess-xfer-001",
                    4,
                    1_700_000_010_300,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Mgo,
                    TransferMessage::Resume(TransferResume {
                        transfer_id: "xfer-002".to_string(),
                        last_verified_chunk_index: Some(2),
                        missing_chunks: vec![3, 4],
                    }),
                ),
            },
            NamedVector {
                name: "transfer_complete".to_string(),
                description: "Final verified transfer completion receipt".to_string(),
                envelope: TransferEnvelope::new(
                    "sess-xfer-001",
                    5,
                    1_700_000_010_400,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Mgo,
                    TransferMessage::Complete(TransferComplete {
                        transfer_id: "xfer-001".to_string(),
                        total_bytes: payload_bytes.len() as u64,
                        sha256_hex: sha,
                        verified: true,
                    }),
                ),
            },
        ],
    }
}

pub fn build_feedback_vectors() -> FeedbackVectorSuite {
    let cases = [
        (
            "feedback_friction_jvs",
            FeedbackKind::Friction,
            PlaneId::Jvs,
            "Overlay card obscured scrollbar briefly",
            "Auto-repositioned card after 120ms.",
            Some(120),
        ),
        (
            "feedback_bug_ori",
            FeedbackKind::Bug,
            PlaneId::Ori,
            "Tool call retried twice on empty selection",
            "Sanitized diagnostic trace attached.",
            Some(45),
        ),
        (
            "feedback_latency_spike_sen",
            FeedbackKind::LatencySpike,
            PlaneId::Sen,
            "Projection frame latency crossed 40ms budget",
            "Observed during 4K display switch.",
            Some(54),
        ),
        (
            "feedback_ui_polish_emo",
            FeedbackKind::UiPolish,
            PlaneId::Emo,
            "Subtle contrast tuning for dark desktop wallpaper",
            "Card border opacity increased to 0.24.",
            None,
        ),
        (
            "feedback_feature_flx_mgo",
            FeedbackKind::Feature,
            PlaneId::Flx,
            "Request multi-hop resume indicator for mgo transfers",
            "Expose progress percentage in jvs status pill.",
            None,
        ),
    ];

    let vectors = cases
        .into_iter()
        .enumerate()
        .map(
            |(idx, (name, kind, plane, summary, details, latency_ms))| NamedVector {
                name: name.to_string(),
                description: format!("Feedback vector covering {kind:?} on plane {plane}"),
                envelope: FeedbackEnvelope::new(
                    "sess-fb-001",
                    (idx + 1) as u64,
                    1_700_000_020_000 + (idx as u64) * 100,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Mgo,
                    FeedbackReport {
                        report_id: format!("fb-00{}", idx + 1),
                        kind,
                        plane,
                        summary: summary.to_string(),
                        details: details.to_string(),
                        context: SanitizedContextSnapshot {
                            foreground_app: "com.apple.TextEdit".to_string(),
                            window_id: Some(4201),
                            focused_ax_role: Some("AXTextArea".to_string()),
                            privacy_masked: false,
                            latency_ms,
                            sanitized_details: json!({
                                "auth_header": "Bearer [REDACTED]",
                                "plane": plane.as_str()
                            }),
                        },
                    },
                ),
            },
        )
        .collect();

    let parity_v1 = FeedbackParitySuite {
        schema_version: FEEDBACK_PROTOCOL.to_string(),
        constants: json!({
            "default_github_repo": DEFAULT_GITHUB_REPO,
            "default_feedback_email": DEFAULT_FEEDBACK_EMAIL,
            "default_anonymous_relay_url": DEFAULT_ANONYMOUS_RELAY_URL,
            "max_anonymous_payload_bytes": MAX_ANONYMOUS_PAYLOAD_BYTES,
            "max_summary_chars": MAX_SUMMARY_CHARS,
            "max_repro_steps": MAX_REPRO_STEPS,
            "max_recent_events": MAX_RECENT_EVENTS,
            "max_stack_summary_chars": MAX_STACK_SUMMARY_CHARS,
            "max_github_url_len": MAX_GITHUB_URL_LEN,
            "max_mailto_url_len": MAX_MAILTO_URL_LEN,
            "default_friction_ring_capacity": DEFAULT_FRICTION_RING_CAPACITY,
            "max_crash_notice_bytes": MAX_CRASH_NOTICE_BYTES
        }),
        three_route_anchor: FeedbackThreeRouteAnchor {
            draft: FeedbackDraft {
                source: FeedbackSource::InApp,
                product: PlaneId::Flx,
                kind: FeedbackKind::Bug,
                summary: "Mesh handshake timed out after Wi-Fi roam".to_string(),
                repro_steps: vec![
                    "Switch Wi-Fi network while transfer is active".to_string(),
                    "Observe reconnect latency spike".to_string(),
                ],
                env: Some(FeedbackEnv {
                    app_version: "0.1.0".to_string(),
                    commit: "wave33".to_string(),
                    os: "macos (aarch64)".to_string(),
                    locale: "zh-Hans".to_string(),
                    theme: "system".to_string(),
                }),
                diagnostics: FeedbackDiagnostics {
                    error_code: Some("MESH_ROAM_TIMEOUT".to_string()),
                    latency_ms: Some(420),
                    recent_events: vec![
                        "roam_detected".to_string(),
                        "derp_fallback_ok".to_string(),
                    ],
                    stack_summary: Some("mesh_roam::probe timed out at 420ms".to_string()),
                },
                include_env: true,
                contact_optional: None,
            },
            expected_schema: FEEDBACK_PROTOCOL.to_string(),
            expected_id_prefix: "fb_".to_string(),
            expected_id_len: 19,
            expected_github_issue_prefix: "https://github.com/flx-network/flx/issues/new?labels=bug&title=%5Bflx%5D%5Bbug%5D%20Mesh%20handshake%20timed%20out%20after%20Wi-Fi%20roam&body=".to_string(),
            expected_github_discussion_prefix: "https://github.com/flx-network/flx/discussions/new?category=q-a&title=%5Bflx%5D%5Bbug%5D%20Mesh%20handshake%20timed%20out%20after%20Wi-Fi%20roam&body=".to_string(),
            expected_mailto_prefix: "mailto:feedback@flx.network?subject=%5Bflx%5D%5Bbug%5D%5Bfb_".to_string(),
            expected_markdown_sections: vec![
                "## [flx][bug] Mesh handshake timed out after Wi-Fi roam".to_string(),
                "- Schema: `sovereign.feedback.v1`".to_string(),
                "- Redaction Verified: `true`".to_string(),
                "### Reproduction Steps".to_string(),
                "### Sanitized Stack Summary".to_string(),
                "### Sanitized Payload (`sovereign.feedback.v1`)".to_string(),
            ],
        },
        redaction_vectors: vec![
            FeedbackRedactionVector {
                name: "subscription_url_and_proxy_uris".to_string(),
                known_terms: vec!["sub.secret-airport.example".to_string()],
                max_chars: MAX_SUMMARY_CHARS,
                raw_input: "Import failed for https://sub.secret-airport.example/api/v1/subscribe?token=secret_sub_99 and vless://550e8400-e29b-41d4-a716-446655440000@hk-edge-01.myvpn.example:443?security=tls".to_string(),
                expected_sanitized: "Import failed for [REDACTED_SUB_URL] and [REDACTED_PROXY_URI]".to_string(),
                expected_min_redactions: 2,
                forbidden_substrings: vec![
                    "secret-airport.example".to_string(),
                    "secret_sub_99".to_string(),
                    "vless://".to_string(),
                    "550e8400-e29b-41d4-a716-446655440000".to_string(),
                    "hk-edge-01.myvpn.example".to_string(),
                ],
            },
            FeedbackRedactionVector {
                name: "secrets_keys_jwt_and_pem_block".to_string(),
                known_terms: vec![],
                max_chars: MAX_SUMMARY_CHARS,
                raw_input: "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyIn0.sig_secret_99 password=TopSecretPass42 wg key YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE= -----BEGIN PRIVATE KEY-----\nMIIEvAIBADANBgkqhkiG9w0BAQEF\n-----END PRIVATE KEY-----".to_string(),
                expected_sanitized: "[REDACTED_AUTH] password=[REDACTED_SECRET] wg key [REDACTED_WG_KEY] [REDACTED_PRIVATE_KEY]".to_string(),
                expected_min_redactions: 4,
                forbidden_substrings: vec![
                    "sig_secret_99".to_string(),
                    "TopSecretPass42".to_string(),
                    "YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE=".to_string(),
                    "MIIEvAIBADANBgkqhkiG9w0BAQEF".to_string(),
                    "BEGIN PRIVATE KEY".to_string(),
                ],
            },
            FeedbackRedactionVector {
                name: "cross_os_user_paths_and_ips".to_string(),
                known_terms: vec!["sg-node-99.internal-edge.net".to_string()],
                max_chars: MAX_SUMMARY_CHARS,
                raw_input: "Node sg-node-99.internal-edge.net at 203.0.113.42 and 192.168.50.19 failed reading /Users/alice_dev/Documents/cfg and /home/bob_ops/.config/flx and C:\\Users\\charlie_win\\Desktop\\cfg".to_string(),
                expected_sanitized: "Node [REDACTED_NODE_HOST] at [REDACTED_IP] and [REDACTED_IP] failed reading /Users/[REDACTED_USER]/Documents/cfg and /home/[REDACTED_USER]/.config/flx and C:\\Users\\[REDACTED_USER]\\Desktop\\cfg".to_string(),
                expected_min_redactions: 6,
                forbidden_substrings: vec![
                    "sg-node-99.internal-edge.net".to_string(),
                    "203.0.113.42".to_string(),
                    "192.168.50.19".to_string(),
                    "alice_dev".to_string(),
                    "bob_ops".to_string(),
                    "charlie_win".to_string(),
                ],
            },
            FeedbackRedactionVector {
                name: "generic_uri_schemes_kv_values_and_lowercase_pem".to_string(),
                known_terms: vec![],
                max_chars: MAX_SUMMARY_CHARS,
                raw_input: "Dial flx://pair?relay=relay.private.example:443&t=secret anytls://pw@jp.node.example:443 socks5h://u:p@203.0.113.5:1080 ssh://root:pw@203.0.113.5:22 tls://8.8.8.8:853 src=203.0.113.42:54321 relay=jp01.private.example:443 id=550e8400-e29b-41d4-a716-446655440000 k=ghp_1234567890abcdef -----begin private key-----\nMIIEvAIBADANBgkqhkiG9w0BAQEF\n-----end private key-----".to_string(),
                expected_sanitized: "Dial [REDACTED_PROXY_URI] [REDACTED_PROXY_URI] [REDACTED_PROXY_URI] [REDACTED_PROXY_URI] [REDACTED_PROXY_URI] src=[REDACTED_IP] relay=[REDACTED_HOST_PORT] id=[REDACTED_UUID] k=[REDACTED_TOKEN] [REDACTED_PRIVATE_KEY]".to_string(),
                expected_min_redactions: 10,
                forbidden_substrings: vec![
                    "flx://".to_string(),
                    "anytls://".to_string(),
                    "socks5h://".to_string(),
                    "ssh://".to_string(),
                    "tls://".to_string(),
                    "relay.private.example".to_string(),
                    "jp.node.example".to_string(),
                    "203.0.113.5".to_string(),
                    "8.8.8.8".to_string(),
                    "203.0.113.42".to_string(),
                    "jp01.private.example".to_string(),
                    "550e8400-e29b-41d4-a716-446655440000".to_string(),
                    "ghp_1234567890abcdef".to_string(),
                    "begin private key".to_string(),
                ],
            },
        ],
        canonical_sources: vec![
            FeedbackSource::InApp,
            FeedbackSource::CrashRecovery,
            FeedbackSource::WebAnon,
            FeedbackSource::Github,
            FeedbackSource::AiAgent,
        ],
        canonical_channels: vec![
            SubmissionChannel::DryRun,
            SubmissionChannel::LocalBundle,
            SubmissionChannel::Mailto,
            SubmissionChannel::GithubUrl,
            SubmissionChannel::AnonymousRelay,
        ],
    };

    FeedbackVectorSuite {
        protocol: FEEDBACK_PROTOCOL.to_string(),
        vectors,
        parity_v1,
    }
}

pub fn build_identity_vectors() -> ProtocolVectorSuite<IdentityEnvelope> {
    let obs = sample_observed_envelope();
    ProtocolVectorSuite {
        protocol: IDENTITY_PROTOCOL.to_string(),
        vectors: vec![
            NamedVector {
                name: "local_identity".to_string(),
                description: "Hardware-attested local sovereign node identity".to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-id-001",
                    1,
                    1_700_000_030_000,
                    MessageOrigin::LocalHardware,
                    PlaneId::Jvs,
                    PlaneId::Ori,
                    IdentityMessage::LocalIdentity(LocalIdentity {
                        node_id: "node-jvs-local-01".to_string(),
                        display_name: "Personal MacBook Sovereign Hub".to_string(),
                        public_key_hex:
                            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
                                .to_string(),
                        created_at_mono_ns: 1_700_000_000_000,
                        hardware_attested: true,
                    }),
                ),
            },
            NamedVector {
                name: "capability_grant".to_string(),
                description: "Scoped capability grant requiring local confirmation".to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-id-001",
                    2,
                    1_700_000_030_100,
                    MessageOrigin::LocalHardware,
                    PlaneId::Jvs,
                    PlaneId::Ori,
                    IdentityMessage::CapabilityGrant(CapabilityGrant {
                        grant_id: "grant-001".to_string(),
                        grantee_plane: PlaneId::Ori,
                        capabilities: vec![
                            "live.action.input".to_string(),
                            "live.project.card_stream".to_string(),
                        ],
                        privacy_ceiling: PrivacyClass::Standard,
                        expires_at_mono_ns: 1_700_300_000_000,
                        requires_local_confirm: true,
                    }),
                ),
            },
            NamedVector {
                name: "human_preemption_0ms".to_string(),
                description: "0ms human preemption mouse/key interrupt event".to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-id-001",
                    3,
                    1_700_000_030_200,
                    MessageOrigin::LocalHardware,
                    PlaneId::Jvs,
                    PlaneId::Ori,
                    IdentityMessage::HumanPreemption(HumanPreemptionEvent {
                        event_id: "preempt-001".to_string(),
                        trigger: PreemptionTrigger::MouseMove,
                        latency_ns: 0,
                        preempted_action_id: Some("act-001".to_string()),
                        t_mono_ns: 1_700_000_030_200,
                    }),
                ),
            },
            NamedVector {
                name: "approval_request".to_string(),
                description: "Approval request anchored to observed_envelope".to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-id-001",
                    4,
                    1_700_000_030_300,
                    MessageOrigin::LocalUds,
                    PlaneId::Ori,
                    PlaneId::Jvs,
                    IdentityMessage::ApprovalRequest(ApprovalRequest {
                        approval_id: "apr-001".to_string(),
                        action_summary: "Click Save button in Draft.md".to_string(),
                        requesting_plane: PlaneId::Ori,
                        observed_envelope: obs,
                        expires_at_mono_ns: 1_700_005_030_300,
                    }),
                ),
            },
            NamedVector {
                name: "approval_decision_approved_local_hardware".to_string(),
                description: "Approved decision originating strictly from LocalHardware"
                    .to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-id-001",
                    5,
                    1_700_000_030_400,
                    MessageOrigin::LocalHardware,
                    PlaneId::Jvs,
                    PlaneId::Ori,
                    IdentityMessage::ApprovalDecision(ApprovalDecision::Approved {
                        approval_id: "apr-001".to_string(),
                        confirm: true,
                        hardware_token: "hw-enclave-sig-001".to_string(),
                        decided_at_mono_ns: 1_700_000_030_400,
                    }),
                ),
            },
            NamedVector {
                name: "approval_decision_denied".to_string(),
                description: "Explicit denial decision".to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-id-001",
                    6,
                    1_700_000_030_500,
                    MessageOrigin::LocalHardware,
                    PlaneId::Jvs,
                    PlaneId::Ori,
                    IdentityMessage::ApprovalDecision(ApprovalDecision::Denied {
                        approval_id: "apr-002".to_string(),
                        reason: "user_cancelled".to_string(),
                        decided_at_mono_ns: 1_700_000_030_500,
                    }),
                ),
            },
            NamedVector {
                name: "approval_decision_expired".to_string(),
                description: "Approval timeout expiration".to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-id-001",
                    7,
                    1_700_000_030_600,
                    MessageOrigin::LocalUds,
                    PlaneId::Jvs,
                    PlaneId::Ori,
                    IdentityMessage::ApprovalDecision(ApprovalDecision::Expired {
                        approval_id: "apr-003".to_string(),
                        decided_at_mono_ns: 1_700_000_030_600,
                    }),
                ),
            },
        ],
    }
}

pub fn build_sensory_vectors() -> SensoryVectorSuite {
    let entries: Vec<(
        &str,
        &str,
        ModalityUri,
        SpatialAnchor,
        f32,
        Value,
        PrivacyClass,
    )> = vec![
        (
            "vision_gaze",
            "Dimension 1 (Vision): eye-tracking gaze fixation",
            ModalityUri::VisionGaze,
            SpatialAnchor::Screen2D {
                display_id: 1,
                x: 960.0,
                y: 540.0,
                width: 24.0,
                height: 24.0,
            },
            0.96,
            json!({"dwell_ms": 180, "pupil_mm": 3.4}),
            PrivacyClass::Standard,
        ),
        (
            "audio_subvocalization",
            "Dimension 2 (Audio): silent subvocalization stream",
            ModalityUri::AudioSubvocalization,
            SpatialAnchor::None,
            0.84,
            json!({"phoneme_seq": ["s", "t", "o", "p"], "snr_db": 18.2}),
            PrivacyClass::Sensitive,
        ),
        (
            "motor_semg",
            "Dimension 3 (Motor): wrist sEMG micro-gesture",
            ModalityUri::MotorSemg,
            SpatialAnchor::World3D {
                x: 0.12,
                y: -0.25,
                z: 0.45,
                qx: 0.0,
                qy: 0.0,
                qz: 0.0,
                qw: 1.0,
            },
            0.91,
            json!({"gesture": "pinch_confirm", "rms_uv": 42.5}),
            PrivacyClass::Standard,
        ),
        (
            "physio_hrv",
            "Dimension 4 (Physio): heart-rate variability cognitive load",
            ModalityUri::PhysioHrv,
            SpatialAnchor::None,
            0.93,
            json!({"rmssd_ms": 58.2, "bpm": 66}),
            PrivacyClass::Sensitive,
        ),
        (
            "chem_olfactory",
            "Dimension 5 (Chem): ambient VOC olfactory signature",
            ModalityUri::ChemOlfactory,
            SpatialAnchor::None,
            0.78,
            json!({"voc_ppb": 140, "profile": "coffee_roast"}),
            PrivacyClass::Public,
        ),
        (
            "bci_eeg",
            "Dimension 6 (BCI): local-only neural EEG bandpower",
            ModalityUri::BciEeg,
            SpatialAnchor::None,
            0.88,
            json!({"alpha_uv": 11.3, "beta_uv": 7.9}),
            PrivacyClass::SoulSecret,
        ),
        (
            "ambient_uwb",
            "Dimension 7 (Ambient): UWB presence ranging",
            ModalityUri::AmbientUwb,
            SpatialAnchor::World3D {
                x: 0.0,
                y: 0.0,
                z: 0.65,
                qx: 0.0,
                qy: 0.0,
                qz: 0.0,
                qw: 1.0,
            },
            0.99,
            json!({"distance_m": 0.65, "azimuth_deg": 4.5}),
            PrivacyClass::Public,
        ),
        (
            "custom_tactile_haptic",
            "Extensible Custom(String) sensory URI",
            ModalityUri::Custom("sensory://tactile/haptic_glove".to_string()),
            SpatialAnchor::WindowRelative {
                window_id: 4201,
                x: 40.0,
                y: 60.0,
                width: 10.0,
                height: 10.0,
            },
            0.89,
            json!({"force_n": 0.45}),
            PrivacyClass::Standard,
        ),
    ];

    let vectors = entries
        .into_iter()
        .enumerate()
        .map(
            |(
                idx,
                (
                    name,
                    description,
                    modality_uri,
                    spatial_anchor,
                    confidence,
                    payload,
                    privacy_class,
                ),
            )| {
                SensoryVectorCase {
                    name: name.to_string(),
                    description: description.to_string(),
                    expected_allows_remote_egress: privacy_class.allows_remote_egress(),
                    envelope: SensoryEnvelope {
                        t_mono_ns: 1_700_000_040_000 + (idx as u64) * 100,
                        modality_uri,
                        spatial_anchor,
                        confidence,
                        payload,
                        privacy_class,
                    },
                }
            },
        )
        .collect();

    SensoryVectorSuite {
        schema: "sovereign.sensory.v1".to_string(),
        vectors,
    }
}

pub fn build_security_rejection_vectors() -> SecurityRejectionSuite {
    let approved = sample_observed_envelope();

    let mut live_secure = approved.clone();
    live_secure.is_secure_field = true;
    live_secure.captured_at_mono_ns += 50_000_000;

    let mut live_app_drift = approved.clone();
    live_app_drift.foreground_app = "com.apple.Terminal".to_string();
    live_app_drift.captured_at_mono_ns += 50_000_000;

    let mut live_window_drift = approved.clone();
    live_window_drift.window_id = 9999;
    live_window_drift.captured_at_mono_ns += 50_000_000;

    let mut live_ax_drift = approved.clone();
    live_ax_drift.focused_ax_role = Some("AXButton".to_string());
    live_ax_drift.captured_at_mono_ns += 50_000_000;

    let mut live_frame_drift = approved.clone();
    live_frame_drift.frame_hash = "00000000000000000000000000000000".to_string();
    live_frame_drift.captured_at_mono_ns += 50_000_000;

    let mut live_stale = approved.clone();
    live_stale.captured_at_mono_ns += 2_000_000_000; // 2000ms > 500ms

    let mut live_clock_regression = approved.clone();
    live_clock_regression.captured_at_mono_ns -= 10_000;

    let mut bad_chunk = TransferChunk::from_bytes("xfer-bad", 0, 1, 0, b"tampered-bytes");
    bad_chunk.sha256_hex = "f".repeat(64);

    SecurityRejectionSuite {
        schema: "sovereign.security-rejections.v1".to_string(),
        cases: vec![
            // 1. Raw wire JSON guard rejections (HARD SECURITY RED LINE)
            SecurityRejectionCase::WireJsonReject {
                name: "remote_wire_confirm_true".to_string(),
                description: "Remote peer raw JSON containing confirm: true MUST be hard-rejected"
                    .to_string(),
                origin: MessageOrigin::RemotePeer,
                raw_json: r#"{"protocol":"sovereign.live.v1","payload":{"approval_id":"apr-1","confirm":true}}"#.to_string(),
                expected_error_code: "REMOTE_CONFIRM_FORBIDDEN".to_string(),
            },
            SecurityRejectionCase::WireJsonReject {
                name: "remote_wire_nested_confirmed_true".to_string(),
                description: "Remote peer raw JSON containing deeply nested confirmed: true MUST be rejected".to_string(),
                origin: MessageOrigin::RemotePeer,
                raw_json: r#"{"meta":{"audit":[{"confirmed":true}]}}"#.to_string(),
                expected_error_code: "REMOTE_CONFIRM_FORBIDDEN".to_string(),
            },
            SecurityRejectionCase::WireJsonReject {
                name: "remote_wire_safety_confirm_local".to_string(),
                description: "Remote peer raw JSON referencing safety.confirm_local MUST be rejected".to_string(),
                origin: MessageOrigin::RemotePeer,
                raw_json: r#"{"protocol":"sovereign.live.v1","payload":{"type":"safety.confirm_local","approval_id":"apr-1","confirm":false}}"#.to_string(),
                expected_error_code: "REMOTE_CONFIRM_FORBIDDEN".to_string(),
            },
            SecurityRejectionCase::WireJsonReject {
                name: "wire_duplicate_key_ok".to_string(),
                description: "Duplicate JSON keys (e.g. {\"ok\":false,\"ok\":true}) MUST be hard-rejected before deserialization".to_string(),
                origin: MessageOrigin::LocalUds,
                raw_json: r#"{"ok":false,"ok":true}"#.to_string(),
                expected_error_code: "DUPLICATE_JSON_KEY".to_string(),
            },
            SecurityRejectionCase::WireJsonReject {
                name: "wire_duplicate_key_confirm_shadow".to_string(),
                description: "Duplicate confirm keys shadowing true/false MUST be hard-rejected".to_string(),
                origin: MessageOrigin::RemotePeer,
                raw_json: r#"{"confirm":true,"confirm":false}"#.to_string(),
                expected_error_code: "DUPLICATE_JSON_KEY".to_string(),
            },
            SecurityRejectionCase::WireJsonReject {
                name: "wire_duplicate_key_unicode_escape".to_string(),
                description: "Unicode-escaped duplicate keys (\"ok\" vs \"\\u006fk\") MUST be hard-rejected".to_string(),
                origin: MessageOrigin::LocalUds,
                raw_json: r#"{"ok":false,"\u006fk":true}"#.to_string(),
                expected_error_code: "DUPLICATE_JSON_KEY".to_string(),
            },
            // 2. Typed envelope origin rejections for local confirmation
            SecurityRejectionCase::LiveEnvelopeReject {
                name: "live_safety_confirm_from_remote_peer".to_string(),
                description: "SafetyConfirmLocal from RemotePeer MUST fail validation".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-sec-001",
                    1,
                    1_700_000_050_000,
                    MessageOrigin::RemotePeer,
                    PlaneId::Flx,
                    PlaneId::Jvs,
                    LiveMessage::SafetyConfirmLocal {
                        approval_id: "apr-900".to_string(),
                        confirm: true,
                        hardware_token: "forged".to_string(),
                        confirmed_at_mono_ns: 1_700_000_050_000,
                    },
                ),
                expected_error_code: "REMOTE_CONFIRM_FORBIDDEN".to_string(),
            },
            SecurityRejectionCase::LiveEnvelopeReject {
                name: "live_safety_confirm_from_local_uds".to_string(),
                description: "SafetyConfirmLocal from LocalUds MUST fail validation".to_string(),
                envelope: LiveEnvelope::new(
                    "sess-sec-001",
                    2,
                    1_700_000_050_100,
                    MessageOrigin::LocalUds,
                    PlaneId::Ori,
                    PlaneId::Jvs,
                    LiveMessage::SafetyConfirmLocal {
                        approval_id: "apr-901".to_string(),
                        confirm: true,
                        hardware_token: "uds-spoof".to_string(),
                        confirmed_at_mono_ns: 1_700_000_050_100,
                    },
                ),
                expected_error_code: "REMOTE_CONFIRM_FORBIDDEN".to_string(),
            },
            SecurityRejectionCase::IdentityEnvelopeReject {
                name: "identity_approval_approved_from_remote_peer".to_string(),
                description: "ApprovalDecision::Approved from RemotePeer MUST fail validation"
                    .to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-sec-001",
                    3,
                    1_700_000_050_200,
                    MessageOrigin::RemotePeer,
                    PlaneId::Flx,
                    PlaneId::Jvs,
                    IdentityMessage::ApprovalDecision(ApprovalDecision::Approved {
                        approval_id: "apr-902".to_string(),
                        confirm: true,
                        hardware_token: "forged".to_string(),
                        decided_at_mono_ns: 1_700_000_050_200,
                    }),
                ),
                expected_error_code: "REMOTE_CONFIRM_FORBIDDEN".to_string(),
            },
            SecurityRejectionCase::IdentityEnvelopeReject {
                name: "identity_approval_approved_from_local_uds".to_string(),
                description: "ApprovalDecision::Approved from LocalUds MUST fail validation"
                    .to_string(),
                envelope: IdentityEnvelope::new(
                    "sess-sec-001",
                    4,
                    1_700_000_050_300,
                    MessageOrigin::LocalUds,
                    PlaneId::Ori,
                    PlaneId::Jvs,
                    IdentityMessage::ApprovalDecision(ApprovalDecision::Approved {
                        approval_id: "apr-903".to_string(),
                        confirm: true,
                        hardware_token: "uds-spoof".to_string(),
                        decided_at_mono_ns: 1_700_000_050_300,
                    }),
                ),
                expected_error_code: "REMOTE_CONFIRM_FORBIDDEN".to_string(),
            },
            // 3. Projection anti-hallucination invariant: window_sharing_none MUST be true
            SecurityRejectionCase::LiveEnvelopeReject {
                name: "project_ink_window_sharing_none_false".to_string(),
                description: "ProjectInk with window_sharing_none=false MUST be rejected"
                    .to_string(),
                envelope: LiveEnvelope::new(
                    "sess-sec-001",
                    5,
                    1_700_000_050_400,
                    MessageOrigin::LocalUds,
                    PlaneId::Sen,
                    PlaneId::Jvs,
                    LiveMessage::ProjectInk {
                        overlay_id: "ov-bad".to_string(),
                        strokes: vec![],
                        ttl_ms: 1000,
                        window_sharing_none: false,
                    },
                ),
                expected_error_code: "WINDOW_SHARING_NONE_REQUIRED".to_string(),
            },
            SecurityRejectionCase::LiveEnvelopeReject {
                name: "project_card_stream_window_sharing_none_false".to_string(),
                description: "ProjectCardStream with window_sharing_none=false MUST be rejected"
                    .to_string(),
                envelope: LiveEnvelope::new(
                    "sess-sec-001",
                    6,
                    1_700_000_050_500,
                    MessageOrigin::LocalUds,
                    PlaneId::Sen,
                    PlaneId::Jvs,
                    LiveMessage::ProjectCardStream {
                        card_id: "card-bad".to_string(),
                        title: "Unsafe".to_string(),
                        markdown_chunk: "echo loop".to_string(),
                        is_final: true,
                        anchor: SpatialAnchor::None,
                        window_sharing_none: false,
                    },
                ),
                expected_error_code: "WINDOW_SHARING_NONE_REQUIRED".to_string(),
            },
            // 4. Fail-Closed Redactor: AXSecureTextField blackout + password manager + secret scrubbing
            SecurityRejectionCase::FailClosedRedaction {
                name: "ax_secure_text_field_fail_closed_blackout".to_string(),
                description: "Focused AXSecureTextField MUST trigger privacy_mask, video_blackout, audio_mute, and scrub secrets".to_string(),
                context: SensitiveContext {
                    foreground_app: "Safari".to_string(),
                    focused_ax_role: Some("AXSecureTextField".to_string()),
                    blacklist_apps: vec![],
                },
                raw_text: "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig password=mySecret99 sk-proj-abcdef1234567890".to_string(),
                expected_privacy_mask: true,
                expected_video_blackout: true,
                expected_audio_mute: true,
                forbidden_substrings: vec![
                    "eyJhbGciOiJIUzI1NiJ9".to_string(),
                    "mySecret99".to_string(),
                    "sk-proj-abcdef1234567890".to_string(),
                ],
            },
            SecurityRejectionCase::FailClosedRedaction {
                name: "password_manager_ori_vault_fail_closed_blackout".to_string(),
                description: "Password manager ori-vault MUST trigger Fail-Closed blackout and scrub GitHub/Google/PEM secrets".to_string(),
                context: SensitiveContext {
                    foreground_app: "ori-vault".to_string(),
                    focused_ax_role: Some("AXWindow".to_string()),
                    blacklist_apps: vec![],
                },
                raw_text: "ghp_1234567890abcdef AIzaSyD-1234567890abcdefGHIJ -----BEGIN PRIVATE KEY-----\nMIIBVQIBADANBgkqhkiG9w0\n-----END PRIVATE KEY-----".to_string(),
                expected_privacy_mask: true,
                expected_video_blackout: true,
                expected_audio_mute: true,
                forbidden_substrings: vec![
                    "ghp_1234567890abcdef".to_string(),
                    "AIzaSyD-1234567890abcdefGHIJ".to_string(),
                    "MIIBVQIBADANBgkqhkiG9w0".to_string(),
                ],
            },
            // 5. Anti-Drift observed_envelope rejections
            SecurityRejectionCase::AntiDriftReject {
                name: "drift_secure_field_fail_closed".to_string(),
                description: "Live secure field focus MUST reject execution Fail-Closed".to_string(),
                approved: approved.clone(),
                live: live_secure,
                max_age_ms: 500,
                expected_error_code: "DRIFT_SECURE_FIELD".to_string(),
            },
            SecurityRejectionCase::AntiDriftReject {
                name: "drift_foreground_app_mismatch".to_string(),
                description: "Foreground app switch after approval MUST reject execution".to_string(),
                approved: approved.clone(),
                live: live_app_drift,
                max_age_ms: 500,
                expected_error_code: "DRIFT_FOREGROUND_APP_MISMATCH".to_string(),
            },
            SecurityRejectionCase::AntiDriftReject {
                name: "drift_window_id_mismatch".to_string(),
                description: "Window ID change after approval MUST reject execution".to_string(),
                approved: approved.clone(),
                live: live_window_drift,
                max_age_ms: 500,
                expected_error_code: "DRIFT_WINDOW_ID_MISMATCH".to_string(),
            },
            SecurityRejectionCase::AntiDriftReject {
                name: "drift_focused_ax_mismatch".to_string(),
                description: "Focused AX element change after approval MUST reject execution".to_string(),
                approved: approved.clone(),
                live: live_ax_drift,
                max_age_ms: 500,
                expected_error_code: "DRIFT_FOCUSED_AX_MISMATCH".to_string(),
            },
            SecurityRejectionCase::AntiDriftReject {
                name: "drift_frame_hash_mismatch".to_string(),
                description: "Frame visual hash change after approval MUST reject execution".to_string(),
                approved: approved.clone(),
                live: live_frame_drift,
                max_age_ms: 500,
                expected_error_code: "DRIFT_FRAME_HASH_MISMATCH".to_string(),
            },
            SecurityRejectionCase::AntiDriftReject {
                name: "drift_stale_envelope".to_string(),
                description: "Approval envelope older than max_age_ms MUST reject execution".to_string(),
                approved: approved.clone(),
                live: live_stale,
                max_age_ms: 500,
                expected_error_code: "DRIFT_STALE_ENVELOPE".to_string(),
            },
            SecurityRejectionCase::AntiDriftReject {
                name: "drift_clock_regression".to_string(),
                description: "Monotonic clock regression MUST reject execution safely".to_string(),
                approved,
                live: live_clock_regression,
                max_age_ms: 500,
                expected_error_code: "DRIFT_CLOCK_REGRESSION".to_string(),
            },
            // 6. Sensory privacy egress & transfer integrity rejections
            SecurityRejectionCase::SensoryEgressReject {
                name: "sensory_soul_secret_remote_egress_forbidden".to_string(),
                description: "SoulSecret sensory envelope MUST never egress remotely".to_string(),
                envelope: SensoryEnvelope {
                    t_mono_ns: 1_700_000_060_000,
                    modality_uri: ModalityUri::BciEeg,
                    spatial_anchor: SpatialAnchor::None,
                    confidence: 0.90,
                    payload: json!({"alpha_uv": 10.1}),
                    privacy_class: PrivacyClass::SoulSecret,
                },
                is_remote: true,
                expected_error_code: "REMOTE_EGRESS_FORBIDDEN".to_string(),
            },
            SecurityRejectionCase::TransferEnvelopeReject {
                name: "transfer_chunk_checksum_mismatch".to_string(),
                description: "Transfer chunk with tampered SHA-256 MUST fail integrity verification".to_string(),
                envelope: TransferEnvelope::new(
                    "sess-sec-001",
                    7,
                    1_700_000_060_100,
                    MessageOrigin::LocalUds,
                    PlaneId::Mgo,
                    PlaneId::Jvs,
                    TransferMessage::Chunk(bad_chunk),
                ),
                expected_error_code: "CHECKSUM_MISMATCH".to_string(),
            },
        ],
    }
}

/// Renders all 6 authoritative vector files as deterministic `(filename, pretty_json)` pairs.
pub fn render_all_vector_files() -> Result<Vec<(&'static str, String)>, serde_json::Error> {
    let entries: Vec<(&'static str, String)> = vec![
        (
            "live.v1.json",
            format!("{}\n", serde_json::to_string_pretty(&build_live_vectors())?),
        ),
        (
            "transfer.v1.json",
            format!(
                "{}\n",
                serde_json::to_string_pretty(&build_transfer_vectors())?
            ),
        ),
        (
            "feedback.v1.json",
            format!(
                "{}\n",
                serde_json::to_string_pretty(&build_feedback_vectors())?
            ),
        ),
        (
            "identity.v1.json",
            format!(
                "{}\n",
                serde_json::to_string_pretty(&build_identity_vectors())?
            ),
        ),
        (
            "sensory-envelope.json",
            format!(
                "{}\n",
                serde_json::to_string_pretty(&build_sensory_vectors())?
            ),
        ),
        (
            "security-rejections.json",
            format!(
                "{}\n",
                serde_json::to_string_pretty(&build_security_rejection_vectors())?
            ),
        ),
    ];
    Ok(entries)
}

/// Writes all deterministic vector JSON files into `out_dir`, creating it if necessary.
pub fn export_vectors_to_dir(out_dir: &Path) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(out_dir)?;
    let rendered = render_all_vector_files().map_err(io::Error::other)?;
    let mut written = Vec::with_capacity(rendered.len());
    for (name, content) in rendered {
        let path = out_dir.join(name);
        fs::write(&path, content)?;
        written.push(path);
    }
    Ok(written)
}
