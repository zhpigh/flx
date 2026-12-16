use std::collections::BTreeMap;
use std::path::PathBuf;

use flx_capture::{OsSysProxyDriver, ProxySnapshotFile, SysProxyManager};
use flx_core::{EffectiveTheme, Profile};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use flx_proto::protocol_capabilities;
use serde_json::{Value, json};

use crate::args::{Commands, SysproxyCommands};
use crate::cmd_wave7::handle_pair_cmd;

/// Handle purely synchronous `--offline` CLI subcommands without spinning up a Tokio runtime (L-002).
pub(crate) fn try_handle_offline_cmd(
    command: &Commands,
    locale_override: Option<&str>,
) -> Option<ResponseEnvelope> {
    match command {
        Commands::Status { offline: true } => Some(build_offline_status_envelope(locale_override)),
        Commands::Protocols { offline: true } => {
            Some(build_offline_protocols_envelope(locale_override))
        }
        Commands::Sysproxy {
            action:
                SysproxyCommands::Status {
                    offline: true,
                    snapshot,
                },
        } => Some(build_offline_sysproxy_status_envelope(
            locale_override,
            snapshot.as_deref(),
        )),
        Commands::Sysproxy {
            action:
                SysproxyCommands::Restore {
                    offline: true,
                    snapshot,
                },
        } => Some(build_offline_sysproxy_restore_envelope(
            locale_override,
            snapshot.as_deref(),
        )),
        Commands::Pair { action } => Some(handle_pair_cmd(action, locale_override)),
        Commands::Feedback { action } => {
            crate::cmd_feedback::try_handle_offline_feedback(action, locale_override)
        }
        _ => None,
    }
}

pub(crate) fn build_offline_status_envelope(locale_override: Option<&str>) -> ResponseEnvelope {
    let profile = Profile::default();
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or(&profile.locale);
    let active_locale = catalog.resolve_locale(loc_pref);
    let effective_theme = profile.theme.resolve_effective(EffectiveTheme::Light);

    ResponseEnvelope::build(
        &catalog,
        loc_pref,
        EnvelopeInput {
            ok: true,
            code: ResponseCode::Ok,
            step_id: Some("status.offline".to_string()),
            retryable: false,
            facts: json!({
                "offline": true,
                "state_version": 0,
                "mode": profile.mode,
                "capture": profile.capture,
                "fake_ip": profile.fake_ip,
                "sniffing": profile.sniffing,
                "kill_switch": profile.kill_switch,
                "theme": profile.theme,
                "effective_theme": effective_theme,
                "locale": profile.locale,
                "active_locale": active_locale,
                "selected_outbound": profile.selected_outbound,
                "node_count": profile.nodes.len(),
            }),
            message_key: MessageKey::StatusOffline,
            params: params(&[("mode", profile.mode.as_str())]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: None,
        },
    )
}

pub(crate) fn build_offline_protocols_envelope(locale_override: Option<&str>) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or("system");
    let caps = protocol_capabilities();
    ResponseEnvelope::build(
        &catalog,
        loc_pref,
        EnvelopeInput {
            ok: true,
            code: ResponseCode::Ok,
            step_id: Some("protocols.offline".to_string()),
            retryable: false,
            facts: json!({
                "offline": true,
                "protocols": caps.protocols,
                "transports": caps.transports,
                "dns_protocols": caps.dns_protocols,
                "features": caps.features,
            }),
            message_key: MessageKey::StatusOffline,
            params: params(&[("mode", "rule")]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: None,
        },
    )
}

pub(crate) fn build_offline_sysproxy_status_envelope(
    locale_override: Option<&str>,
    snapshot_path: Option<&str>,
) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or("system");
    let snap_path = snapshot_path
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("flx-sysproxy-snapshot.json"));
    let persisted = ProxySnapshotFile::new(&snap_path).load().ok().flatten();
    let (probe_ok, probe_val, probe_err) = match OsSysProxyDriver::default().probe_live() {
        Ok(p) => (true, serde_json::to_value(p).unwrap_or(Value::Null), None),
        Err(e) => (false, Value::Null, Some(e.to_string())),
    };
    ResponseEnvelope::build(
        &catalog,
        loc_pref,
        EnvelopeInput {
            ok: probe_ok,
            code: if probe_ok {
                ResponseCode::Ok
            } else {
                ResponseCode::InternalError
            },
            step_id: Some("sysproxy.status.offline".to_string()),
            retryable: false,
            facts: json!({
                "offline": true,
                "probe_ok": probe_ok,
                "probe": probe_val,
                "probe_error": probe_err,
                "snapshot_path": snap_path.display().to_string(),
                "snapshot_present": persisted.is_some(),
                "snapshot_record": persisted,
            }),
            message_key: MessageKey::StatusOffline,
            params: params(&[("mode", "rule")]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: probe_err,
        },
    )
}

pub(crate) fn build_offline_sysproxy_restore_envelope(
    locale_override: Option<&str>,
    snapshot_path: Option<&str>,
) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or("system");
    let snap_path = snapshot_path
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("flx-sysproxy-snapshot.json"));
    let file = ProxySnapshotFile::new(&snap_path);
    let svc = file
        .load()
        .ok()
        .flatten()
        .and_then(|rec| rec.service_name)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "auto".to_string());
    let driver = OsSysProxyDriver::live(svc);
    match SysProxyManager::restore_from_snapshot_file(&driver, &file) {
        Ok(restored) => ResponseEnvelope::build(
            &catalog,
            loc_pref,
            EnvelopeInput {
                ok: true,
                code: ResponseCode::Ok,
                step_id: Some("sysproxy.restore.offline".to_string()),
                retryable: false,
                facts: json!({
                    "offline": true,
                    "restored": restored,
                    "snapshot_path": snap_path.display().to_string(),
                    "snapshot_present": file.load().ok().flatten().is_some(),
                }),
                message_key: MessageKey::StatusOffline,
                params: params(&[("mode", "rule")]),
                next_action_key: None,
                next_action_params: BTreeMap::new(),
                diagnostic: None,
            },
        ),
        Err(err) => ResponseEnvelope::build(
            &catalog,
            loc_pref,
            EnvelopeInput {
                ok: false,
                code: ResponseCode::InternalError,
                step_id: Some("sysproxy.restore.offline".to_string()),
                retryable: false,
                facts: json!({
                    "offline": true,
                    "restored": false,
                    "snapshot_path": snap_path.display().to_string(),
                }),
                message_key: MessageKey::ErrInvalidArgument,
                params: params(&[("field", "sysproxy")]),
                next_action_key: None,
                next_action_params: BTreeMap::new(),
                diagnostic: Some(err.to_string()),
            },
        ),
    }
}
