use crate::error::DriftError;
use serde::{Deserialize, Serialize};

/// Snapshot of the UI / screen state observed at approval time and re-verified before execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedEnvelope {
    pub frame_hash: String,
    pub foreground_app: String,
    pub window_id: u64,
    pub focused_ax_role: Option<String>,
    pub focused_ax_title: Option<String>,
    pub is_secure_field: bool,
    pub captured_at_mono_ns: u64,
}

/// Post-approval anti-drift verifier ensuring the live UI still matches the approved envelope.
pub struct AntiDriftValidator;

impl AntiDriftValidator {
    /// Verifies that `live` matches `approved` within `max_age_ms` and is not on a secure field.
    ///
    /// Rejection order:
    /// 1. Fail-Closed secure field (`live.is_secure_field`, `approved.is_secure_field`, or
    ///    `focused_ax_role == "AXSecureTextField"` on either envelope).
    /// 2. Monotonic clock regression (`live.captured_at_mono_ns < approved.captured_at_mono_ns`).
    /// 3. Foreground app mismatch.
    /// 4. Window ID mismatch.
    /// 5. Focused accessibility element mismatch (`focused_ax_role` or `focused_ax_title`).
    /// 6. Visual frame hash mismatch.
    /// 7. Staleness (`live - approved > max_age_ms * 1_000_000`).
    pub fn verify(
        approved: &ObservedEnvelope,
        live: &ObservedEnvelope,
        max_age_ms: u64,
    ) -> Result<(), DriftError> {
        let live_secure_role = live
            .focused_ax_role
            .as_deref()
            .is_some_and(|r| r.trim().eq_ignore_ascii_case("AXSecureTextField"));
        let approved_secure_role = approved
            .focused_ax_role
            .as_deref()
            .is_some_and(|r| r.trim().eq_ignore_ascii_case("AXSecureTextField"));

        if live.is_secure_field
            || approved.is_secure_field
            || live_secure_role
            || approved_secure_role
        {
            return Err(DriftError::SecureFieldFocused);
        }

        if live.captured_at_mono_ns < approved.captured_at_mono_ns {
            return Err(DriftError::ClockRegression {
                approved_ns: approved.captured_at_mono_ns,
                live_ns: live.captured_at_mono_ns,
            });
        }

        if approved.foreground_app != live.foreground_app {
            return Err(DriftError::ForegroundAppMismatch {
                approved: approved.foreground_app.clone(),
                live: live.foreground_app.clone(),
            });
        }

        if approved.window_id != live.window_id {
            return Err(DriftError::WindowIdMismatch {
                approved: approved.window_id,
                live: live.window_id,
            });
        }

        if approved.focused_ax_role != live.focused_ax_role
            || approved.focused_ax_title != live.focused_ax_title
        {
            return Err(DriftError::FocusedAxMismatch {
                approved_role: approved.focused_ax_role.clone(),
                live_role: live.focused_ax_role.clone(),
                approved_title: approved.focused_ax_title.clone(),
                live_title: live.focused_ax_title.clone(),
            });
        }

        if approved.frame_hash != live.frame_hash {
            return Err(DriftError::FrameHashMismatch {
                approved: approved.frame_hash.clone(),
                live: live.frame_hash.clone(),
            });
        }

        let age_ns = live.captured_at_mono_ns - approved.captured_at_mono_ns;
        let max_age_ns = max_age_ms.saturating_mul(1_000_000);
        if age_ns > max_age_ns {
            return Err(DriftError::StaleEnvelope { age_ns, max_age_ns });
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline_envelope() -> ObservedEnvelope {
        ObservedEnvelope {
            frame_hash: "a1b2c3d4e5f6".to_string(),
            foreground_app: "com.apple.TextEdit".to_string(),
            window_id: 4201,
            focused_ax_role: Some("AXTextArea".to_string()),
            focused_ax_title: Some("Notes.txt".to_string()),
            is_secure_field: false,
            captured_at_mono_ns: 10_000_000_000,
        }
    }

    #[test]
    fn verify_succeeds_within_age_limit() {
        let approved = baseline_envelope();
        let mut live = baseline_envelope();
        live.captured_at_mono_ns += 250_000_000; // 250 ms
        assert!(AntiDriftValidator::verify(&approved, &live, 500).is_ok());
    }

    #[test]
    fn verify_rejects_secure_field_fail_closed() {
        let approved = baseline_envelope();
        let mut live = baseline_envelope();
        live.is_secure_field = true;
        let err = AntiDriftValidator::verify(&approved, &live, 500).unwrap_err();
        assert_eq!(err, DriftError::SecureFieldFocused);
        assert_eq!(err.code(), "DRIFT_SECURE_FIELD");
    }

    #[test]
    fn verify_rejects_ax_secure_text_field_role_even_when_flag_is_false() {
        let approved = baseline_envelope();
        let mut live = baseline_envelope();
        live.is_secure_field = false;
        live.focused_ax_role = Some("AXSecureTextField".to_string());
        let err = AntiDriftValidator::verify(&approved, &live, 500).unwrap_err();
        assert_eq!(err, DriftError::SecureFieldFocused);
        assert_eq!(err.code(), "DRIFT_SECURE_FIELD");
    }

    #[test]
    fn verify_rejects_all_drift_conditions() {
        let approved = baseline_envelope();

        let mut app_drift = baseline_envelope();
        app_drift.foreground_app = "com.apple.Terminal".to_string();
        assert_eq!(
            AntiDriftValidator::verify(&approved, &app_drift, 500)
                .unwrap_err()
                .code(),
            "DRIFT_FOREGROUND_APP_MISMATCH"
        );

        let mut win_drift = baseline_envelope();
        win_drift.window_id = 9999;
        assert_eq!(
            AntiDriftValidator::verify(&approved, &win_drift, 500)
                .unwrap_err()
                .code(),
            "DRIFT_WINDOW_ID_MISMATCH"
        );

        let mut ax_drift = baseline_envelope();
        ax_drift.focused_ax_role = Some("AXButton".to_string());
        assert_eq!(
            AntiDriftValidator::verify(&approved, &ax_drift, 500)
                .unwrap_err()
                .code(),
            "DRIFT_FOCUSED_AX_MISMATCH"
        );

        let mut frame_drift = baseline_envelope();
        frame_drift.frame_hash = "deadbeef".to_string();
        assert_eq!(
            AntiDriftValidator::verify(&approved, &frame_drift, 500)
                .unwrap_err()
                .code(),
            "DRIFT_FRAME_HASH_MISMATCH"
        );

        let mut stale = baseline_envelope();
        stale.captured_at_mono_ns += 500_000_001;
        assert_eq!(
            AntiDriftValidator::verify(&approved, &stale, 500)
                .unwrap_err()
                .code(),
            "DRIFT_STALE_ENVELOPE"
        );

        let mut regressed = baseline_envelope();
        regressed.captured_at_mono_ns -= 1;
        assert_eq!(
            AntiDriftValidator::verify(&approved, &regressed, 500)
                .unwrap_err()
                .code(),
            "DRIFT_CLOCK_REGRESSION"
        );
    }
}
