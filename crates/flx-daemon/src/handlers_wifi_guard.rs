//! Public / Untrusted Wi-Fi Auto-Guard JSON-RPC handler (`wifi.guard` / `network.wifi_status`).
//!
//! Enforces:
//! - L-010 fail-closed `parse_plane_context` & `UntrustedExternal` taint rejection.
//! - Strict Human-only guard for configuration and SSID evaluation.
//! - RSI #06 zero-trust deserialization via `UntrustedWifiGuardDto`.
//! - RSI #09 `0600` atomic + `.bak` persistence for `wifi-guard.json`.
//! - RSI #10 `dry_run: true` zero-side-effect evaluation (never mutates state or consumes tokens).

use flx_core::cjson as json;
use flx_core::{
    GuardrailError, JsonObj, UntrustedWifiAction, save_wifi_guard_atomic, validate_ssid,
    validate_trusted_ssids,
};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::Value;

use crate::handlers::{err_env, ok_env};
use crate::runtime::DaemonRuntime;

/// Untrusted JSON ingress DTO for `wifi.guard` / `network.wifi_status` (RSI #06).
#[derive(Debug)]
struct UntrustedWifiGuardDto {
    action: Option<String>,
    enabled: Option<bool>,
    trusted_ssids: Option<Vec<String>>,
    untrusted_action: Option<String>,
    ssid: Option<String>,
    captive_portal: Option<bool>,
    dry_run: Option<bool>,
    reason: Option<String>,
}

fn parse_wifi_guard_dto(p: &Value) -> Result<UntrustedWifiGuardDto, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    Ok(UntrustedWifiGuardDto {
        action: obj.opt_str("action")?,
        enabled: obj.opt_bool("enabled")?,
        trusted_ssids: obj.opt_str_vec("trusted_ssids")?,
        untrusted_action: obj.opt_str("untrusted_action")?,
        ssid: obj.opt_str("ssid")?,
        captive_portal: obj.opt_bool("captive_portal")?,
        dry_run: obj.opt_bool("dry_run")?,
        reason: obj.opt_str("reason")?,
    })
}

pub(crate) async fn handle_wifi_guard(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match crate::handlers_util::parse_strict_human_ctx(
        rt,
        catalog,
        locale_pref,
        p,
        ("wifi.guard", "wifi.guard"),
        "untrusted_external cannot query or mutate Wi-Fi guard policy",
        "Wi-Fi guard inspection, configuration, and SSID transitions are strictly human-only",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };
    let dto = match parse_wifi_guard_dto(p) {
        Ok(d) => d,
        Err(err) => return err_env(catalog, locale_pref, "wifi.guard", err),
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
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "wifi.guard",
            "action",
            &format!("unsupported wifi.guard action '{action}'"),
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
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "wifi.guard",
                "ssid",
                "SSID must not contain control characters",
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
            flx_core::jval(&ev)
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
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "wifi.guard",
                "wifi_guard_path",
                &err.to_string(),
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
        flx_core::jval(&eval)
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
