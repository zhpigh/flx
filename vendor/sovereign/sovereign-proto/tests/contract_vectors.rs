use serde_json::Value;
use sovereign_proto::anti_drift::AntiDriftValidator;
use sovereign_proto::feedback::{
    build_feedback_preview, validate_feedback_policy, FeedbackDraft, FeedbackEndpoints,
    FeedbackKind, FeedbackPolicyCheck, FeedbackSanitizer, FeedbackSource, SubmissionChannel,
    DEFAULT_ANONYMOUS_RELAY_URL, DEFAULT_FEEDBACK_EMAIL, DEFAULT_FRICTION_RING_CAPACITY,
    DEFAULT_GITHUB_REPO, FEEDBACK_PROTOCOL, MAX_ANONYMOUS_PAYLOAD_BYTES, MAX_CRASH_NOTICE_BYTES,
    MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN, MAX_RECENT_EVENTS, MAX_REPRO_STEPS,
    MAX_STACK_SUMMARY_CHARS, MAX_SUMMARY_CHARS,
};
use sovereign_proto::identity::{validate_wire_json, IdentityEnvelope};
use sovereign_proto::live::LiveEnvelope;
use sovereign_proto::redactor::{Redactor, REDACTED_MARKER};
use sovereign_proto::transfer::{verify_chunk, TransferEnvelope, TransferMessage};
use sovereign_proto::vectors::{
    render_all_vector_files, FeedbackVectorSuite, ProtocolVectorSuite, SecurityRejectionCase,
    SecurityRejectionSuite, SensoryVectorSuite, VECTOR_FILES,
};
use std::fs;
use std::path::PathBuf;

fn vectors_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("contracts")
        .join("vectors")
}

#[test]
fn committed_vectors_match_generator_output_exactly() {
    let dir = vectors_dir();
    let generated = render_all_vector_files().expect("render vectors");
    assert_eq!(generated.len(), VECTOR_FILES.len());

    for (filename, expected_json) in generated {
        let path = dir.join(filename);
        let actual_json = fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "missing committed contract vector {}: {e}. Run `CARGO_BUILD_JOBS=2 cargo run --bin export-vectors`.",
                path.display()
            )
        });
        assert_eq!(
            actual_json, expected_json,
            "committed vector {filename} drifted from generator output"
        );
    }
}

#[test]
fn live_v1_vectors_roundtrip_and_validate() {
    let raw = fs::read_to_string(vectors_dir().join("live.v1.json")).expect("read live.v1.json");
    let suite: ProtocolVectorSuite<LiveEnvelope> =
        serde_json::from_str(&raw).expect("parse live.v1.json");
    assert_eq!(suite.protocol, "sovereign.live.v1");
    assert_eq!(suite.vectors.len(), 13);

    for vec_case in suite.vectors {
        vec_case
            .envelope
            .validate()
            .unwrap_or_else(|e| panic!("live vector {} failed validation: {e}", vec_case.name));
        let re_encoded = serde_json::to_string(&vec_case.envelope).expect("re-serialize");
        let roundtripped: LiveEnvelope = serde_json::from_str(&re_encoded).expect("re-deserialize");
        assert_eq!(
            roundtripped, vec_case.envelope,
            "roundtrip mismatch on {}",
            vec_case.name
        );
    }
}

#[test]
fn transfer_v1_vectors_roundtrip_validate_and_verify_sha256() {
    let raw =
        fs::read_to_string(vectors_dir().join("transfer.v1.json")).expect("read transfer.v1.json");
    let suite: ProtocolVectorSuite<TransferEnvelope> =
        serde_json::from_str(&raw).expect("parse transfer.v1.json");
    assert_eq!(suite.protocol, "sovereign.transfer.v1");
    assert_eq!(suite.vectors.len(), 5);

    for vec_case in suite.vectors {
        vec_case
            .envelope
            .validate()
            .unwrap_or_else(|e| panic!("transfer vector {} failed validation: {e}", vec_case.name));
        if let TransferMessage::Chunk(ref chunk) = vec_case.envelope.payload {
            let bytes = verify_chunk(chunk).expect("chunk SHA-256 verification");
            assert!(!bytes.is_empty());
        }
        let re_encoded = serde_json::to_string(&vec_case.envelope).expect("re-serialize");
        let roundtripped: TransferEnvelope =
            serde_json::from_str(&re_encoded).expect("re-deserialize");
        assert_eq!(roundtripped, vec_case.envelope);
    }
}

#[test]
fn feedback_v1_vectors_roundtrip_and_validate() {
    let raw =
        fs::read_to_string(vectors_dir().join("feedback.v1.json")).expect("read feedback.v1.json");
    let suite: FeedbackVectorSuite = serde_json::from_str(&raw).expect("parse feedback.v1.json");
    assert_eq!(suite.protocol, "sovereign.feedback.v1");
    assert_eq!(suite.vectors.len(), 5);

    for vec_case in suite.vectors {
        vec_case
            .envelope
            .validate()
            .unwrap_or_else(|e| panic!("feedback vector {} failed validation: {e}", vec_case.name));
        let re_encoded = serde_json::to_string(&vec_case.envelope).expect("re-serialize");
        let roundtripped = serde_json::from_str(&re_encoded).expect("re-deserialize");
        assert_eq!(vec_case.envelope, roundtripped);
    }

    // Verify committed self-contained sovereign.feedback.v1 parity vectors.
    let parity = suite.parity_v1;
    assert_eq!(parity.schema_version, FEEDBACK_PROTOCOL);
    for rv in &parity.redaction_vectors {
        let sanitizer = FeedbackSanitizer::new(rv.known_terms.clone());
        let (clean, report) = sanitizer.sanitize_text(&rv.raw_input, rv.max_chars);
        assert_eq!(
            clean, rv.expected_sanitized,
            "redaction mismatch on {}",
            rv.name
        );
        assert!(
            report.redactions_applied >= rv.expected_min_redactions,
            "redaction count too low on {}: got {}",
            rv.name,
            report.redactions_applied
        );
        for forbidden in &rv.forbidden_substrings {
            assert!(
                !clean.contains(forbidden),
                "forbidden substring {forbidden:?} leaked in {}: {clean}",
                rv.name
            );
        }
    }

    let anchor = &parity.three_route_anchor;
    let preview = build_feedback_preview(
        &anchor.draft,
        &FeedbackSanitizer::default(),
        &FeedbackEndpoints::default(),
    )
    .expect("build committed anchor preview");
    assert_eq!(preview.payload.schema, anchor.expected_schema);
    assert!(preview.payload.id.starts_with(&anchor.expected_id_prefix));
    assert_eq!(preview.payload.id.len(), anchor.expected_id_len);
    assert!(preview.payload.redaction_verified);
    assert!(preview
        .channels
        .github
        .issue_url
        .starts_with(&anchor.expected_github_issue_prefix));
    assert!(preview
        .channels
        .github
        .discussion_url
        .starts_with(&anchor.expected_github_discussion_prefix));
    assert!(preview
        .channels
        .mailto
        .mailto_url
        .starts_with(&anchor.expected_mailto_prefix));
    assert!(preview.channels.github.issue_url.len() <= MAX_GITHUB_URL_LEN);
    assert!(preview.channels.mailto.mailto_url.len() <= MAX_MAILTO_URL_LEN);
    for section in &anchor.expected_markdown_sections {
        assert!(
            preview.markdown_bundle.contains(section),
            "missing markdown section: {section}"
        );
    }
}

#[test]
fn feedback_v1_cross_repo_flx_contract_parity_when_present() {
    let flx_vectors_path = std::env::var_os("FLX_REPO_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Projects").join("flx")))
        .map(|root| {
            root.join("contracts")
                .join("feedback-contract-vectors.json")
        });
    let Some(flx_vectors_path) = flx_vectors_path.filter(|p| p.is_file()) else {
        return;
    };

    let raw = fs::read_to_string(flx_vectors_path).expect("read flx feedback contract vectors");
    let doc: Value = serde_json::from_str(&raw).expect("parse flx feedback contract vectors");

    // 1. Constants parity
    assert_eq!(doc["schema_version"], FEEDBACK_PROTOCOL);
    assert_eq!(doc["constants"]["default_github_repo"], DEFAULT_GITHUB_REPO);
    assert_eq!(
        doc["constants"]["default_feedback_email"],
        DEFAULT_FEEDBACK_EMAIL
    );
    assert_eq!(
        doc["constants"]["default_anonymous_relay_url"],
        DEFAULT_ANONYMOUS_RELAY_URL
    );
    assert_eq!(
        doc["constants"]["max_anonymous_payload_bytes"].as_u64(),
        Some(MAX_ANONYMOUS_PAYLOAD_BYTES as u64)
    );
    assert_eq!(
        doc["constants"]["max_summary_chars"].as_u64(),
        Some(MAX_SUMMARY_CHARS as u64)
    );
    assert_eq!(
        doc["constants"]["max_repro_steps"].as_u64(),
        Some(MAX_REPRO_STEPS as u64)
    );
    assert_eq!(
        doc["constants"]["max_recent_events"].as_u64(),
        Some(MAX_RECENT_EVENTS as u64)
    );
    assert_eq!(
        doc["constants"]["max_stack_summary_chars"].as_u64(),
        Some(MAX_STACK_SUMMARY_CHARS as u64)
    );
    assert_eq!(
        doc["constants"]["max_github_url_len"].as_u64(),
        Some(MAX_GITHUB_URL_LEN as u64)
    );
    assert_eq!(
        doc["constants"]["max_mailto_url_len"].as_u64(),
        Some(MAX_MAILTO_URL_LEN as u64)
    );
    assert_eq!(
        doc["constants"]["default_friction_ring_capacity"].as_u64(),
        Some(DEFAULT_FRICTION_RING_CAPACITY as u64)
    );
    assert_eq!(
        doc["constants"]["max_crash_notice_bytes"].as_u64(),
        Some(MAX_CRASH_NOTICE_BYTES as u64)
    );

    // 2. Enum wire & alias parity
    for src in doc["enums"]["FeedbackSource"]["canonical_wire"]
        .as_array()
        .unwrap()
    {
        let s = src.as_str().unwrap();
        assert_eq!(FeedbackSource::parse(s).unwrap().as_str(), s);
    }
    for (alias, canon) in doc["enums"]["FeedbackSource"]["accepted_aliases"]
        .as_object()
        .unwrap()
    {
        assert_eq!(
            FeedbackSource::parse(alias).unwrap().as_str(),
            canon.as_str().unwrap()
        );
    }
    for kind in doc["enums"]["FeedbackKind"]["canonical_wire"]
        .as_array()
        .unwrap()
    {
        let k = kind.as_str().unwrap();
        assert_eq!(FeedbackKind::parse(k).unwrap().as_str(), k);
    }
    for (alias, canon) in doc["enums"]["FeedbackKind"]["accepted_aliases"]
        .as_object()
        .unwrap()
    {
        assert_eq!(
            FeedbackKind::parse(alias).unwrap().as_str(),
            canon.as_str().unwrap()
        );
    }
    for ch in doc["enums"]["SubmissionChannel"]["canonical_wire"]
        .as_array()
        .unwrap()
    {
        let c = ch.as_str().unwrap();
        assert_eq!(SubmissionChannel::parse(c).unwrap().as_str(), c);
    }

    // 3. Three-route submission anchor parity
    let anchor = &doc["three_route_submission_anchor"];
    let draft: FeedbackDraft =
        serde_json::from_value(anchor["draft"].clone()).expect("deserialize anchor draft");
    let preview = build_feedback_preview(
        &draft,
        &FeedbackSanitizer::default(),
        &FeedbackEndpoints::default(),
    )
    .expect("build anchor preview");
    let exp = &anchor["expected"];
    assert_eq!(preview.payload.schema, exp["schema"].as_str().unwrap());
    assert!(preview
        .payload
        .id
        .starts_with(exp["id_prefix"].as_str().unwrap()));
    assert_eq!(
        preview.payload.id.len(),
        exp["id_len"].as_u64().unwrap() as usize
    );
    assert_eq!(
        preview.payload.redaction_verified,
        exp["redaction_verified"].as_bool().unwrap()
    );
    assert_eq!(
        preview.channels.anonymous_relay.endpoint,
        exp["anonymous_relay"]["endpoint"].as_str().unwrap()
    );
    assert_eq!(
        preview.channels.anonymous_relay.max_bytes,
        exp["anonymous_relay"]["max_bytes"].as_u64().unwrap() as usize
    );
    assert_eq!(
        preview.channels.anonymous_relay.within_limit,
        exp["anonymous_relay"]["within_limit"].as_bool().unwrap()
    );
    assert_eq!(
        preview.channels.anonymous_relay.requires_consent,
        exp["anonymous_relay"]["requires_consent"]
            .as_bool()
            .unwrap()
    );
    assert!(preview
        .channels
        .github
        .issue_url
        .starts_with(exp["github"]["issue_url_prefix"].as_str().unwrap()));
    assert!(preview
        .channels
        .github
        .discussion_url
        .starts_with(exp["github"]["discussion_url_prefix"].as_str().unwrap()));
    assert!(
        preview.channels.github.issue_url.len()
            <= exp["github"]["max_url_len"].as_u64().unwrap() as usize
    );
    assert!(preview
        .channels
        .mailto
        .mailto_url
        .starts_with(exp["mailto"]["mailto_url_prefix"].as_str().unwrap()));
    assert!(
        preview.channels.mailto.mailto_url.len()
            <= exp["mailto"]["max_url_len"].as_u64().unwrap() as usize
    );
    for section in exp["markdown_required_sections"].as_array().unwrap() {
        let s = section.as_str().unwrap();
        assert!(
            preview.markdown_bundle.contains(s),
            "missing anchor markdown section: {s}"
        );
    }

    // 4. Redaction vectors byte-for-byte parity
    for rv in doc["redaction_vectors"].as_array().unwrap() {
        let name = rv["name"].as_str().unwrap();
        let known: Vec<String> = rv["known_terms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let max_chars = rv["max_chars"].as_u64().unwrap() as usize;
        let raw_input = rv["raw_input"].as_str().unwrap();
        let expected_sanitized = rv["expected_sanitized"].as_str().unwrap();
        let min_redactions = rv["expected_min_redactions"].as_u64().unwrap() as usize;

        let sanitizer = FeedbackSanitizer::new(known);
        let (clean, rep) = sanitizer.sanitize_text(raw_input, max_chars);
        assert_eq!(clean, expected_sanitized, "flx redaction vector {name}");
        assert!(
            rep.redactions_applied >= min_redactions,
            "flx redaction count {name}: got {}",
            rep.redactions_applied
        );
        for forb in rv["forbidden_substrings"].as_array().unwrap() {
            let f = forb.as_str().unwrap();
            assert!(!clean.contains(f), "flx vector {name} leaked {f:?}");
        }
    }

    // 5. UTF-8 CJK vectors parity
    for cv in doc["utf8_cjk_vectors"].as_array().unwrap() {
        let name = cv["name"].as_str().unwrap();
        let known: Vec<String> = cv["known_terms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let sanitizer = FeedbackSanitizer::new(known);
        if let Some(summary) = cv.get("summary").and_then(Value::as_str) {
            let (clean, _) = sanitizer.sanitize_text(summary, MAX_SUMMARY_CHARS);
            for exp_sub in cv["expected_contains"].as_array().unwrap() {
                assert!(
                    clean.contains(exp_sub.as_str().unwrap()),
                    "cjk vector {name} missing {:?} in {clean}",
                    exp_sub
                );
            }
            for forb in cv["forbidden_substrings"].as_array().unwrap() {
                assert!(
                    !clean.contains(forb.as_str().unwrap()),
                    "cjk vector {name} leaked {:?}",
                    forb
                );
            }
        } else {
            let phrase = cv["repeat_phrase"].as_str().unwrap();
            let repeat_count = cv["repeat_count"].as_u64().unwrap() as usize;
            let draft = FeedbackDraft {
                summary: phrase.repeat(repeat_count),
                ..FeedbackDraft::default()
            };
            let prev = build_feedback_preview(&draft, &sanitizer, &FeedbackEndpoints::default())
                .expect("cjk overlong preview");
            assert!(
                prev.payload.summary.chars().count()
                    <= cv["expected_max_summary_chars"].as_u64().unwrap() as usize
            );
            assert!(
                prev.channels.github.issue_url.len()
                    <= cv["expected_github_url_max_len"].as_u64().unwrap() as usize
            );
            assert!(
                prev.channels.mailto.mailto_url.len()
                    <= cv["expected_mailto_url_max_len"].as_u64().unwrap() as usize
            );
        }
    }

    // 6. All 7 negative vectors parity
    for nv in doc["negative_vectors"].as_array().unwrap() {
        let name = nv["name"].as_str().unwrap();
        let method = nv["rpc_method"].as_str().unwrap();
        let params = &nv["params"];
        let is_submit = method == "feedback.submit";
        let channel = params
            .get("channel")
            .and_then(Value::as_str)
            .and_then(SubmissionChannel::parse)
            .unwrap_or(SubmissionChannel::DryRun);
        let policy = FeedbackPolicyCheck {
            actor_kind: params
                .get("actor_kind")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            trust: params
                .get("trust")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            channel,
            user_consented: params
                .get("user_consented")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            bundle_dir: params
                .get("bundle_dir")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            relay_url_override: params
                .get("relay_url")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            is_submit,
        };
        let policy_res = validate_feedback_policy(&policy);
        let expected_resp = nv["expected_response_code"].as_str().unwrap();
        if let Err(err) = policy_res {
            let mapped = match err.code() {
                "CONSENT_REQUIRED" | "UNAUTHORIZED" => "UNAUTHORIZED",
                "INVALID_ARGUMENT" | "EMPTY_FIELD" => "INVALID_ARGUMENT",
                other => other,
            };
            assert_eq!(mapped, expected_resp, "negative vector {name}: {err}");
        } else {
            // Policy allowed; summary validation must fail closed (e.g. empty_summary_rejected).
            let draft = FeedbackDraft {
                summary: params
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                ..FeedbackDraft::default()
            };
            let err = build_feedback_preview(
                &draft,
                &FeedbackSanitizer::default(),
                &FeedbackEndpoints::default(),
            )
            .expect_err(&format!("expected error for negative vector {name}"));
            assert_eq!(err.code(), "EMPTY_FIELD", "negative vector {name}");
            assert_eq!(expected_resp, "INVALID_ARGUMENT", "negative vector {name}");
        }
    }
}

#[test]
fn identity_v1_vectors_roundtrip_and_validate() {
    let raw =
        fs::read_to_string(vectors_dir().join("identity.v1.json")).expect("read identity.v1.json");
    let suite: ProtocolVectorSuite<IdentityEnvelope> =
        serde_json::from_str(&raw).expect("parse identity.v1.json");
    assert_eq!(suite.protocol, "sovereign.identity.v1");
    assert_eq!(suite.vectors.len(), 7);

    for vec_case in suite.vectors {
        vec_case
            .envelope
            .validate()
            .unwrap_or_else(|e| panic!("identity vector {} failed validation: {e}", vec_case.name));
        let re_encoded = serde_json::to_string(&vec_case.envelope).expect("re-serialize");
        let roundtripped: IdentityEnvelope =
            serde_json::from_str(&re_encoded).expect("re-deserialize");
        assert_eq!(roundtripped, vec_case.envelope);
    }
}

#[test]
fn sensory_envelope_vectors_roundtrip_and_enforce_privacy_egress() {
    let raw = fs::read_to_string(vectors_dir().join("sensory-envelope.json"))
        .expect("read sensory-envelope.json");
    let suite: SensoryVectorSuite =
        serde_json::from_str(&raw).expect("parse sensory-envelope.json");
    assert_eq!(suite.vectors.len(), 8);

    for vec_case in suite.vectors {
        vec_case
            .envelope
            .validate()
            .unwrap_or_else(|e| panic!("sensory vector {} failed validation: {e}", vec_case.name));
        assert_eq!(
            vec_case.envelope.privacy_class.allows_remote_egress(),
            vec_case.expected_allows_remote_egress,
            "egress mismatch on {}",
            vec_case.name
        );
        if vec_case.expected_allows_remote_egress {
            assert!(vec_case.envelope.validate_for_egress(true).is_ok());
        } else {
            assert_eq!(
                vec_case
                    .envelope
                    .validate_for_egress(true)
                    .unwrap_err()
                    .code(),
                "REMOTE_EGRESS_FORBIDDEN"
            );
        }
        let re_encoded = serde_json::to_string(&vec_case.envelope).expect("re-serialize");
        let roundtripped = serde_json::from_str(&re_encoded).expect("re-deserialize");
        assert_eq!(vec_case.envelope, roundtripped);
    }
}

#[test]
fn security_rejection_vectors_match_exact_error_codes_and_fail_closed_rules() {
    let raw = fs::read_to_string(vectors_dir().join("security-rejections.json"))
        .expect("read security-rejections.json");
    let suite: SecurityRejectionSuite =
        serde_json::from_str(&raw).expect("parse security-rejections.json");
    assert!(suite.cases.len() >= 18);

    let redactor = Redactor::new();

    for case in suite.cases {
        match case {
            SecurityRejectionCase::WireJsonReject {
                name,
                origin,
                raw_json,
                expected_error_code,
                ..
            } => {
                let err = validate_wire_json(origin, &raw_json)
                    .expect_err(&format!("expected wire reject for {name}"));
                assert_eq!(err.code(), expected_error_code, "case={name}");
            }
            SecurityRejectionCase::LiveEnvelopeReject {
                name,
                envelope,
                expected_error_code,
                ..
            } => {
                let err = envelope
                    .validate()
                    .expect_err(&format!("expected live reject for {name}"));
                assert_eq!(err.code(), expected_error_code, "case={name}");
            }
            SecurityRejectionCase::IdentityEnvelopeReject {
                name,
                envelope,
                expected_error_code,
                ..
            } => {
                let err = envelope
                    .validate()
                    .expect_err(&format!("expected identity reject for {name}"));
                assert_eq!(err.code(), expected_error_code, "case={name}");
            }
            SecurityRejectionCase::TransferEnvelopeReject {
                name,
                envelope,
                expected_error_code,
                ..
            } => {
                let err = envelope
                    .validate()
                    .expect_err(&format!("expected transfer reject for {name}"));
                assert_eq!(err.code(), expected_error_code, "case={name}");
            }
            SecurityRejectionCase::SensoryEgressReject {
                name,
                envelope,
                is_remote,
                expected_error_code,
                ..
            } => {
                let err = envelope
                    .validate_for_egress(is_remote)
                    .expect_err(&format!("expected sensory egress reject for {name}"));
                assert_eq!(err.code(), expected_error_code, "case={name}");
            }
            SecurityRejectionCase::FailClosedRedaction {
                name,
                context,
                raw_text,
                expected_privacy_mask,
                expected_video_blackout,
                expected_audio_mute,
                forbidden_substrings,
                ..
            } => {
                let decision = redactor.evaluate_context(&context);
                assert_eq!(decision.privacy_mask, expected_privacy_mask, "case={name}");
                assert_eq!(
                    decision.video_blackout, expected_video_blackout,
                    "case={name}"
                );
                assert_eq!(decision.audio_mute, expected_audio_mute, "case={name}");

                let scrubbed = redactor.redact_str(&raw_text);
                assert!(scrubbed.contains(REDACTED_MARKER), "case={name}");
                for secret in forbidden_substrings {
                    assert!(
                        !scrubbed.contains(&secret),
                        "case={name}: secret leaked in scrubbed text: {scrubbed}"
                    );
                }
            }
            SecurityRejectionCase::AntiDriftReject {
                name,
                approved,
                live,
                max_age_ms,
                expected_error_code,
                ..
            } => {
                let err = AntiDriftValidator::verify(&approved, &live, max_age_ms)
                    .expect_err(&format!("expected anti-drift reject for {name}"));
                assert_eq!(err.code(), expected_error_code, "case={name}");
            }
        }
    }
}
