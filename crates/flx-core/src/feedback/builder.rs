//! Three-route zero-barrier feedback preview, consent gate, and local bundle builder.

use std::path::Path;

use crate::config::persistence::write_atomic_file_no_backup;
use crate::feedback::fs_guard::ensure_secure_dir_0700;
use crate::feedback::sanitizer::FeedbackSanitizer;
use crate::feedback::schema::{
    AnonymousRelayOption, FEEDBACK_SCHEMA_VERSION, FeedbackDiagnostics, FeedbackDraft,
    FeedbackEndpoints, FeedbackEnv, FeedbackError, FeedbackKind, FeedbackPayload, FeedbackPreview,
    GithubSubmissionOption, LocalBundleFiles, MAX_ANONYMOUS_PAYLOAD_BYTES, MAX_GITHUB_URL_LEN,
    MAX_MAILTO_URL_LEN, MAX_RECENT_EVENTS, MAX_REPRO_STEPS, MAX_STACK_SUMMARY_CHARS,
    MAX_SUMMARY_CHARS, MailtoSubmissionOption, RedactionReport, SubmissionChannels,
};

/// Generate a random `fb_<16-hex>` identifier using OS entropy (`getrandom`).
pub fn generate_feedback_id(prefix: &str) -> String {
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    let mut hex = String::with_capacity(prefix.len() + 17);
    hex.push_str(prefix);
    hex.push('_');
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Build a 100% plaintext-previewable, fail-closed sanitized feedback package and all 3 routes.
pub fn build_feedback_preview(
    draft: &FeedbackDraft,
    sanitizer: &FeedbackSanitizer,
    endpoints: &FeedbackEndpoints,
) -> Result<FeedbackPreview, FeedbackError> {
    let mut report = RedactionReport::default();

    let (summary, r_sum) = sanitizer.sanitize_text(draft.summary.trim(), MAX_SUMMARY_CHARS);
    report.merge(&r_sum);
    if summary.trim().is_empty() {
        return Err(FeedbackError::EmptySummary);
    }

    let mut repro_steps = Vec::new();
    for step in draft.repro_steps.iter().take(MAX_REPRO_STEPS) {
        let (clean, r) = sanitizer.sanitize_text(step.trim(), 240);
        report.merge(&r);
        if !clean.trim().is_empty() {
            repro_steps.push(clean);
        }
    }

    let raw_env = if draft.include_env {
        draft.env.clone().unwrap_or_default()
    } else {
        FeedbackEnv {
            app_version: "omitted".to_string(),
            commit: "omitted".to_string(),
            os: "omitted".to_string(),
            locale: "omitted".to_string(),
            theme: "omitted".to_string(),
        }
    };
    let env = sanitize_env(&raw_env, sanitizer, &mut report);

    let diagnostics = sanitize_diagnostics(&draft.diagnostics, sanitizer, &mut report);

    let contact_optional = draft
        .contact_optional
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| {
            let (clean, r) = sanitizer.sanitize_text(s, 128);
            report.merge(&r);
            let trimmed = clean.trim().to_string();
            (!trimmed.is_empty()).then_some(trimmed)
        });

    let mut payload = FeedbackPayload {
        schema: FEEDBACK_SCHEMA_VERSION.to_string(),
        id: generate_feedback_id("fb"),
        source: draft.source,
        product: draft.product,
        kind: draft.kind,
        summary,
        repro_steps,
        env,
        diagnostics,
        redaction_verified: false,
        contact_optional,
    };

    // Verify ALL payload fields (including contact_optional) fail-closed before marking verified.
    let verify_json = crate::to_compact_json_string(&payload)?;
    sanitizer
        .verify_clean(&verify_json)
        .map_err(FeedbackError::RedactionVerificationFailed)?;

    payload.redaction_verified = true;
    report.verified = true;

    let json_plaintext = crate::to_pretty_json_string(&payload)?;
    let compact_json = crate::to_compact_json_string(&payload)?;
    let markdown_bundle = format_markdown_bundle(&payload, &json_plaintext);

    let payload_bytes = compact_json.len();
    let anonymous_relay = AnonymousRelayOption {
        endpoint: endpoints.anonymous_relay_url.clone(),
        compact_json,
        payload_bytes,
        max_bytes: MAX_ANONYMOUS_PAYLOAD_BYTES,
        within_limit: payload_bytes <= MAX_ANONYMOUS_PAYLOAD_BYTES,
        requires_consent: true,
    };

    let github = build_github_option(&payload, &markdown_bundle, &endpoints.github_repo);
    let mailto = build_mailto_option(&payload, &markdown_bundle, &endpoints.feedback_email);

    Ok(FeedbackPreview {
        payload,
        json_plaintext,
        markdown_bundle,
        redaction_report: report,
        channels: SubmissionChannels {
            anonymous_relay,
            github,
            mailto,
        },
    })
}

/// Hard fail-closed gate that MUST pass before any feedback leaves the machine or exports.
pub fn validate_submit_gate(
    preview: &FeedbackPreview,
    user_consented: bool,
    for_anonymous_relay: bool,
) -> Result<(), FeedbackError> {
    if !user_consented {
        return Err(FeedbackError::ConsentRequired);
    }
    if !preview.payload.redaction_verified || !preview.redaction_report.verified {
        return Err(FeedbackError::RedactionVerificationFailed(
            "payload redaction_verified flag is false".to_string(),
        ));
    }
    if for_anonymous_relay && !preview.channels.anonymous_relay.within_limit {
        return Err(FeedbackError::PayloadTooLarge {
            actual: preview.channels.anonymous_relay.payload_bytes,
            max: preview.channels.anonymous_relay.max_bytes,
        });
    }
    Ok(())
}

/// Atomically persist the sanitized JSON and Markdown diagnostic bundle (`0700` dir, `0600` files, no symlinks).
pub fn write_local_bundle(
    dir: &Path,
    preview: &FeedbackPreview,
    user_consented: bool,
) -> Result<LocalBundleFiles, FeedbackError> {
    validate_submit_gate(preview, user_consented, false)?;
    let id = preview.payload.id.as_str();
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(FeedbackError::InvalidConfig(
            "invalid feedback_id".to_string(),
        ));
    }
    let safe_dir = ensure_secure_dir_0700(dir, true)?;
    let json_path = safe_dir.join(format!("{id}.json"));
    let markdown_path = safe_dir.join(format!("{id}.md"));
    write_atomic_file_no_backup(&json_path, preview.json_plaintext.as_bytes())?;
    write_atomic_file_no_backup(&markdown_path, preview.markdown_bundle.as_bytes())?;
    Ok(LocalBundleFiles {
        json_path: json_path.display().to_string(),
        markdown_path: markdown_path.display().to_string(),
    })
}

fn sanitize_env(
    env: &FeedbackEnv,
    sanitizer: &FeedbackSanitizer,
    report: &mut RedactionReport,
) -> FeedbackEnv {
    let mut clean = |s: &str, cap: usize| {
        let (v, r) = sanitizer.sanitize_text(s, cap);
        report.merge(&r);
        v
    };
    FeedbackEnv {
        app_version: clean(&env.app_version, 64),
        commit: clean(&env.commit, 64),
        os: clean(&env.os, 96),
        locale: clean(&env.locale, 32),
        theme: clean(&env.theme, 32),
    }
}

fn sanitize_diagnostics(
    diag: &FeedbackDiagnostics,
    sanitizer: &FeedbackSanitizer,
    report: &mut RedactionReport,
) -> FeedbackDiagnostics {
    let error_code = diag.error_code.as_deref().and_then(|c| {
        let (clean, r) = sanitizer.sanitize_text(c.trim(), 96);
        report.merge(&r);
        (!clean.is_empty()).then_some(clean)
    });
    let mut recent_events = Vec::new();
    for ev in diag.recent_events.iter().take(MAX_RECENT_EVENTS) {
        let (clean, r) = sanitizer.sanitize_text(ev.trim(), 200);
        report.merge(&r);
        if !clean.is_empty() {
            recent_events.push(clean);
        }
    }
    let stack_summary = diag.stack_summary.as_deref().and_then(|s| {
        let (clean, r) = sanitizer.sanitize_text(s.trim(), MAX_STACK_SUMMARY_CHARS);
        report.merge(&r);
        (!clean.is_empty()).then_some(clean)
    });
    FeedbackDiagnostics {
        error_code,
        latency_ms: diag.latency_ms,
        recent_events,
        stack_summary,
    }
}

fn format_markdown_bundle(payload: &FeedbackPayload, json_plaintext: &str) -> String {
    let mut md = String::new();
    md.push_str(&format!(
        "## [{}][{}] {}\n\n",
        payload.product.as_str(),
        payload.kind.as_str(),
        payload.summary
    ));
    md.push_str(&format!("- Schema: `{}`\n", payload.schema));
    md.push_str(&format!("- Feedback ID: `{}`\n", payload.id));
    md.push_str(&format!(
        "- App Version: `{}` ({})\n",
        payload.env.app_version, payload.env.commit
    ));
    md.push_str(&format!(
        "- OS: `{}` | Locale: `{}` | Theme: `{}`\n",
        payload.env.os, payload.env.locale, payload.env.theme
    ));
    md.push_str(&format!(
        "- Redaction Verified: `{}`\n",
        payload.redaction_verified
    ));
    if let Some(ref code) = payload.diagnostics.error_code {
        md.push_str(&format!("- Error Code: `{code}`\n"));
    }
    if let Some(ms) = payload.diagnostics.latency_ms {
        md.push_str(&format!("- Latency: `{ms} ms`\n"));
    }
    if !payload.repro_steps.is_empty() {
        md.push_str("\n### Reproduction Steps\n");
        for (idx, step) in payload.repro_steps.iter().enumerate() {
            md.push_str(&format!("{}. {step}\n", idx + 1));
        }
    }
    if let Some(ref stack) = payload.diagnostics.stack_summary {
        md.push_str("\n### Sanitized Stack Summary\n```text\n");
        md.push_str(stack);
        md.push_str("\n```\n");
    }
    md.push_str("\n### Sanitized Payload (`sovereign.feedback.v1`)\n```json\n");
    md.push_str(json_plaintext);
    md.push_str("\n```\n");
    md
}

fn build_github_option(
    payload: &FeedbackPayload,
    markdown_bundle: &str,
    repo: &str,
) -> GithubSubmissionOption {
    let clean_repo = repo.trim().trim_matches('/');
    let title = format!(
        "[{}][{}] {}",
        payload.product.as_str(),
        payload.kind.as_str(),
        truncate_chars(&payload.summary, 80)
    );
    let label = match payload.kind {
        FeedbackKind::Bug => "bug",
        FeedbackKind::Feature => "enhancement",
        FeedbackKind::Friction => "friction",
        FeedbackKind::Crash => "crash",
    };
    let category = match payload.kind {
        FeedbackKind::Feature => "ideas",
        _ => "q-a",
    };
    let issue_prefix = format!(
        "https://github.com/{clean_repo}/issues/new?labels={}&title={}&body=",
        percent_encode(label),
        percent_encode(&title)
    );
    let (issue_body, issue_trunc) =
        fit_encoded_body(&issue_prefix, markdown_bundle, MAX_GITHUB_URL_LEN);
    let issue_url = format!("{issue_prefix}{issue_body}");

    let disc_prefix = format!(
        "https://github.com/{clean_repo}/discussions/new?category={}&title={}&body=",
        percent_encode(category),
        percent_encode(&title)
    );
    let (disc_body, disc_trunc) =
        fit_encoded_body(&disc_prefix, markdown_bundle, MAX_GITHUB_URL_LEN);
    let discussion_url = format!("{disc_prefix}{disc_body}");

    GithubSubmissionOption {
        issue_url,
        discussion_url,
        truncated: issue_trunc || disc_trunc,
        markdown_bundle: markdown_bundle.to_string(),
    }
}

fn build_mailto_option(
    payload: &FeedbackPayload,
    markdown_bundle: &str,
    recipient: &str,
) -> MailtoSubmissionOption {
    let recipient_clean = recipient.trim();
    let subject = format!(
        "[{}][{}][{}] {}",
        payload.product.as_str(),
        payload.kind.as_str(),
        payload.id,
        truncate_chars(&payload.summary, 72)
    );
    let prefix = format!(
        "mailto:{recipient_clean}?subject={}&body=",
        percent_encode(&subject)
    );
    let (body_enc, truncated) = fit_encoded_body(&prefix, markdown_bundle, MAX_MAILTO_URL_LEN);
    MailtoSubmissionOption {
        mailto_url: format!("{prefix}{body_enc}"),
        recipient: recipient_clean.to_string(),
        subject,
        truncated,
        markdown_bundle: markdown_bundle.to_string(),
    }
}

fn fit_encoded_body(prefix: &str, body: &str, max_total_len: usize) -> (String, bool) {
    let encoded_full = percent_encode(body);
    if prefix.len() + encoded_full.len() <= max_total_len {
        return (encoded_full, false);
    }
    let suffix = percent_encode("\n\n[Truncated for URL limit: paste full copied Markdown bundle]");
    let budget = max_total_len.saturating_sub(prefix.len() + suffix.len());
    let mut enc = String::with_capacity(budget + suffix.len());
    for ch in body.chars() {
        let mut buf = [0u8; 4];
        let piece = percent_encode(ch.encode_utf8(&mut buf));
        if enc.len() + piece.len() > budget {
            break;
        }
        enc.push_str(&piece);
    }
    enc.push_str(&suffix);
    (enc, true)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}

/// RFC 3986 percent-encoding for URL query components (zero external crate).
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}
