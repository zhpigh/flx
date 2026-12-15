//! Public / Untrusted Wi-Fi Auto-Guard JSON-RPC handler (`wifi.guard` / `network.wifi_status`).
//!
//! Enforces:
//! - L-010 fail-closed `parse_plane_context` & `UntrustedExternal` taint rejection.
//! - Strict Human-only guard for configuration and SSID evaluation.
//! - RSI #06 zero-trust deserialization via `UntrustedWifiGuardDto`.
//! - RSI #09 `0600` atomic + `.bak` persistence for `wifi-guard.json`.
//! - RSI #10 `dry_run: true` zero-side-effect evaluation (never mutates state or consumes tokens).

use flx_core::{
    GuardrailError, UntrustedWifiAction, save_wifi_guard_atomic, validate_ssid,
    validate_trusted_ssids,
};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_sub::is_strict_human;
use crate::runtime::DaemonRuntime;

/// Untrusted JSON ingress DTO for `wifi.guard` / `network.wifi_status` (RSI #06).
#[derive(Debug, Deserialize)]
struct UntrustedWifiGuardDto {
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    trusted_ssids: Option<Vec<String>>,
    #[serde(default)]
    untrusted_action: Option<String>,
    #[serde(default)]
    ssid: Option<String>,
    #[serde(default)]
    captive_portal: Option<bool>,
    #[serde(default)]
    dry_run: Option<bool>,
    #[serde(default)]
    reason: Option<String>,
}

pub(crate) async fn handle_wifi_guard(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "wifi.guard", err),
    };
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "wifi.guard",
                "wifi.guard",
                "untrusted_external cannot query or mutate Wi-Fi guard policy",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "wifi.guard", err);
    }
    // P1-3: Enforce strict Human-only BEFORE status or DTO parsing to prevent SSID PII leaks to AI.
    if !is_strict_human(&actor, p) {
        return err_env(
            catalog,
            locale_pref,
            "wifi.guard",
            GuardrailError::unauthorized(
                "wifi.guard",
                "Wi-Fi guard inspection, configuration, and SSID transitions are strictly human-only",
            ),
        );
    }
    let dto: UntrustedWifiGuardDto = match serde_json::from_value(p.clone()) {
        Ok(d) => d,
        Err(err) => {
            return err_env(
                catalog,
                locale_pref,
                "wifi.guard",
                GuardrailError::invalid_argument("params", &err.to_string()),
            );
        }
    };

    let has_config =
        dto.enabled.is_some() || dto.trusted_ssids.is_some() || dto.untrusted_action.is_some();
    let has_eval = dto.ssid.is_some() || dto.captive_portal.is_some();
    let action = dto
        .action
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| {
            if has_eval {
                "evaluate".to_string()
            } else if has_config {
                "configure".to_string()
            } else {
                "status".to_string()
            }
        });
    // P2-2: Reject unknown action verbs fail-closed.
    if !matches!(action.as_str(), "status" | "configure" | "evaluate") {
        return err_env(
            catalog,
            locale_pref,
            "wifi.guard",
            GuardrailError::invalid_argument(
                "action",
                &format!("unsupported wifi.guard action '{action}'"),
            ),
        );
    }

    if action == "status" && !has_config && !has_eval {
        let state_version = rt.cp.status().await.state_version;
        let policy = rt.wifi_guard.read().await.to_view();
        return ok_env(
            catalog,
            locale_pref,
            "wifi.guard",
            json!({
                "state_version": state_version,
                "action": "status",
                "dry_run": false,
                "policy": policy,
                "evaluation": Value::Null,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &state_version.to_string())]),
        );
    }

    let validated_ssids = match dto.trusted_ssids {
        Some(ref list) => match validate_trusted_ssids(list) {
            Ok(v) => Some(v),
            Err(err) => return err_env(catalog, locale_pref, "wifi.guard", err),
        },
        None => None,
    };
    let validated_action = match dto.untrusted_action {
        Some(ref raw) => match UntrustedWifiAction::parse(raw) {
            Ok(a) => Some(a),
            Err(err) => return err_env(catalog, locale_pref, "wifi.guard", err),
        },
        None => None,
    };
    let validated_ssid = match dto.ssid {
        Some(ref raw) if !raw.trim().is_empty() => match validate_ssid(raw) {
            Ok(s) => Some(s),
            Err(err) => return err_env(catalog, locale_pref, "wifi.guard", err),
        },
        Some(ref raw) if raw.chars().any(char::is_control) => {
            return err_env(
                catalog,
                locale_pref,
                "wifi.guard",
                GuardrailError::invalid_argument(
                    "ssid",
                    "SSID must not contain control characters",
                ),
            );
        }
        _ => None,
    };
    let captive_portal = dto.captive_portal.unwrap_or(false);
    let dry_run = dto.dry_run.unwrap_or(false);
    let reason = dto.reason.as_deref().unwrap_or("wifi.guard");

    // RSI #10: `dry_run: true` evaluates purely against a cloned candidate with ZERO state mutation.
    if dry_run {
        let status = rt.cp.status().await;
        let live_policy = rt.wifi_guard.read().await.clone();
        let mut candidate = live_policy.clone();
        candidate.update_config(dto.enabled, validated_ssids, validated_action);
        let evaluation = if has_eval || action == "evaluate" {
            let (ev, _) = candidate.evaluate(
                validated_ssid.as_deref(),
                captive_portal,
                status.mode,
                &status.selected_outbound,
                true,
            );
            serde_json::to_value(&ev).unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        return ok_env(
            catalog,
            locale_pref,
            "wifi.guard",
            json!({
                "state_version": status.state_version,
                "action": action,
                "dry_run": true,
                "policy": live_policy.to_view(),
                "evaluation": evaluation,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &status.state_version.to_string())]),
        );
    }

    if has_config {
        let mut guard = rt.wifi_guard.write().await;
        let mut next = guard.clone();
        next.update_config(dto.enabled, validated_ssids, validated_action);
        let path_opt = rt.wifi_guard_path.lock().ok().and_then(|g| g.clone());
        if let Some(path) = path_opt
            && let Err(err) = save_wifi_guard_atomic(&path, &next)
        {
            return err_env(
                catalog,
                locale_pref,
                "wifi.guard",
                GuardrailError::invalid_argument("wifi_guard_path", &err.to_string()),
            );
        }
        *guard = next;
        let detail = format!(
            "enabled={},trusted_count={},untrusted_action={}",
            guard.enabled,
            guard.trusted_ssids.len(),
            guard.untrusted_action.as_wire_str()
        );
        drop(guard);
        if let Err(err) = rt
            .cp
            .record_audited_mutation(&actor, "wifi_guard_config", reason, detail, &ctx)
            .await
        {
            return err_env(catalog, locale_pref, "wifi.guard", err);
        }
    }

    let evaluation = if has_eval || action == "evaluate" {
        let status = rt.cp.status().await;
        let (mut eval, tr) = {
            let guard = rt.wifi_guard.read().await;
            guard.evaluate(
                validated_ssid.as_deref(),
                captive_portal,
                status.mode,
                &status.selected_outbound,
                false,
            )
        };
        let mut switched = false;
        if let Some(ref target_ob) = tr.target_outbound
            && *target_ob != status.selected_outbound
        {
            if let Err(err) = rt
                .cp
                .propose_select_node_with_context(&actor, target_ob, reason, &ctx)
                .await
            {
                return err_env(catalog, locale_pref, "wifi.guard", err);
            }
            switched = true;
        }
        if let Some(target_mode) = tr.target_mode
            && target_mode != status.mode
        {
            if let Err(err) = rt
                .cp
                .propose_mode_switch_with_context(&actor, target_mode, reason, &ctx)
                .await
            {
                return err_env(catalog, locale_pref, "wifi.guard", err);
            }
            switched = true;
        }
        rt.wifi_guard.write().await.commit_transition(tr);
        let after = rt.cp.status().await;
        eval.applied = switched;
        eval.effective_outbound = after.selected_outbound;
        eval.effective_mode = after.mode.as_str().to_string();
        let detail = format!(
            "trust_state={:?},decision={:?},applied={},outbound={},mode={}",
            eval.trust_state,
            eval.decision,
            eval.applied,
            eval.effective_outbound,
            eval.effective_mode
        );
        if let Err(err) = rt
            .cp
            .record_audited_mutation(&actor, "wifi_guard_evaluate", reason, detail, &ctx)
            .await
        {
            return err_env(catalog, locale_pref, "wifi.guard", err);
        }
        serde_json::to_value(&eval).unwrap_or(Value::Null)
    } else {
        Value::Null
    };

    let state_version = rt.cp.status().await.state_version;
    let policy = rt.wifi_guard.read().await.to_view();
    ok_env(
        catalog,
        locale_pref,
        "wifi.guard",
        json!({
            "state_version": state_version,
            "action": action,
            "dry_run": false,
            "policy": policy,
            "evaluation": evaluation,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &state_version.to_string())]),
    )
}
