use flx_capture::{OsSysProxyDriver, ProxySnapshotFile, probe_tun_capability};
use flx_core::GuardrailError;
use flx_i18n::{GLOBAL_LOCALE_REGISTRY, LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let status_snapshot = rt.cp.status().await;
    let mixed_listen = rt.mixed_status().await.map(|m| m.listen_addr);
    let tun_cap = probe_tun_capability();
    let mut facts = serde_json::to_value(&status_snapshot).unwrap_or_else(|_| json!({}));
    if let Some(obj) = facts.as_object_mut() {
        obj.insert(
            "available_themes".into(),
            json!([
                "system",
                "light",
                "dark",
                "midnight",
                "warm-paper",
                "high-contrast"
            ]),
        );
        obj.insert(
            "supported_locales_count".into(),
            json!(GLOBAL_LOCALE_REGISTRY.len()),
        );
        obj.insert("mixed_listen".into(), json!(mixed_listen));
        obj.insert("tun_capability".into(), json!(tun_cap));
    }
    ok_env(
        catalog,
        locale_pref,
        "status",
        facts,
        MessageKey::StatusRunning,
        params(&[
            ("mode", status_snapshot.mode.as_str()),
            ("outbound", &status_snapshot.selected_outbound),
        ]),
    )
}

pub(crate) async fn handle_sysproxy_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let probe = OsSysProxyDriver::default().probe_live();
    let snap_path = rt.sysproxy_snapshot_path();
    let snap_file = ProxySnapshotFile::new(&snap_path);
    let persisted = snap_file.load().ok().flatten();
    let managed_active = rt
        .sysproxy
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| m.is_active()))
        .unwrap_or(false);

    let (probe_ok, probe_val, probe_err) = match probe {
        Ok(p) => (true, serde_json::to_value(p).unwrap_or(Value::Null), None),
        Err(e) => (false, Value::Null, Some(e.to_string())),
    };

    ok_env(
        catalog,
        locale_pref,
        "sysproxy.status",
        json!({
            "state_version": st.state_version,
            "managed_active": managed_active,
            "probe_ok": probe_ok,
            "probe": probe_val,
            "probe_error": probe_err,
            "snapshot_path": snap_path.display().to_string(),
            "snapshot_present": persisted.is_some(),
            "snapshot_record": persisted,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_sysproxy_restore(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "sysproxy.restore", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("sysproxy restore");

    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "sysproxy.restore",
                reason,
                "untrusted_external cannot mutate OS system proxy",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "sysproxy.restore", err);
    }

    match rt.restore_sysproxy() {
        Ok(restored) => {
            let st = rt.cp.status().await;
            let snap_path = rt.sysproxy_snapshot_path();
            let snapshot_present = ProxySnapshotFile::new(&snap_path)
                .load()
                .ok()
                .flatten()
                .is_some();
            ok_env(
                catalog,
                locale_pref,
                "sysproxy.restore",
                json!({
                    "state_version": st.state_version,
                    "restored": restored,
                    "snapshot_path": snap_path.display().to_string(),
                    "snapshot_present": snapshot_present,
                }),
                MessageKey::StatusConnected,
                params(&[("version", &st.state_version.to_string())]),
            )
        }
        Err(err) => err_env(
            catalog,
            locale_pref,
            "sysproxy.restore",
            GuardrailError::invalid_argument("sysproxy", &err.to_string()),
        ),
    }
}
