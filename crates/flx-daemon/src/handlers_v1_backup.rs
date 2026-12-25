//! V1 Encrypted Backup & Migration (`.flxbackup`) daemon RPC handlers:
//! `backup.export` and `backup.import`.

use std::path::PathBuf;

use flx_core::cjson as json;
use flx_core::{
    BackupBundle, BackupCircleRecord, BackupMeshMetadata, BackupSubscriptionRecord,
    FLX_BACKUP_SCHEMA_VERSION, GuardrailError, JsonObj, export_flx_backup_file,
    import_flx_backup_file, save_subscriptions_atomic,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_wave18_pair::{now_unix_secs, require_human_trusted};
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_backup_rpc(
    is_import: bool,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    if is_import {
        Box::pin(handle_backup_import(rt, cat, loc, p)).await
    } else {
        Box::pin(handle_backup_export(rt, cat, loc, p)).await
    }
}

fn parse_path_and_passphrase(p: &Value) -> Result<(PathBuf, String), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(&["path", "passphrase"], RPC_META_KEYS)?;
    let path_str = obj.req_str("path")?;
    let trimmed = path_str.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "path",
            "backup file path must be non-empty without control characters",
        ));
    }
    let passphrase = obj.req_str("passphrase")?;
    if passphrase.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "passphrase",
            "backup passphrase must not be empty",
        ));
    }
    Ok((PathBuf::from(trimmed), passphrase))
}

async fn handle_backup_export(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "backup.export";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let (path, passphrase) = match parse_path_and_passphrase(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let (profile, user_rules, node_policies) = rt.cp.export_backup_state().await;
    let subscriptions: Vec<BackupSubscriptionRecord> = rt
        .subscriptions
        .read()
        .await
        .iter()
        .map(BackupSubscriptionRecord::from_meta)
        .collect();
    let rulesets = rt.v1.rulesets.read().await.clone();
    let open_access = rt.v1.open_access.read().await.clone();
    let circles: Vec<BackupCircleRecord> = rt
        .wave31
        .circles
        .read()
        .await
        .list_circles()
        .into_iter()
        .map(|c| BackupCircleRecord {
            circle_id: c.circle_id,
            display_name: c.display_name,
            enabled: c.enabled,
        })
        .collect();
    let mesh_identity = {
        let mesh = rt.mesh.read().await;
        let snap = mesh.status_snapshot();
        BackupMeshMetadata {
            local_node_id: snap.local_node_id,
            local_pubkey_fingerprint: snap.local_pubkey_fingerprint,
            self_device_name: mesh.self_profile.name.clone(),
            shields_up: mesh.shields_up,
            allow_exit_node: mesh.self_profile.allow_exit_node,
            share_local_subnet: mesh.self_profile.share_local_subnet,
            subnet_cidrs: mesh.self_profile.subnet_cidrs.clone(),
            custom_relay_url: mesh.relay_pool.custom_relay_url(),
        }
    };
    let preferences = json!({
        "theme": profile.theme.as_str(),
        "locale": profile.locale,
        "mode": profile.mode.as_str(),
        "fake_ip": profile.fake_ip,
        "sniffing": profile.sniffing,
        "kill_switch": profile.kill_switch,
    });

    let counts = json!({
        "nodes": profile.nodes.len(),
        "rules": user_rules.len(),
        "subscriptions": subscriptions.len(),
        "remote_rulesets": rulesets.remote_sets.len(),
        "circles": circles.len(),
    });
    let bundle = BackupBundle {
        schema_version: FLX_BACKUP_SCHEMA_VERSION,
        created_at_unix: now_unix_secs(),
        profile,
        user_rules,
        node_policies,
        subscriptions,
        rulesets,
        circles,
        mesh_identity,
        open_access,
        preferences,
    };

    let bytes_written = match export_flx_backup_file(&path, &bundle, &passphrase) {
        Ok(n) => n,
        Err(err) => {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("backup", &err.to_string()),
            );
        }
    };

    let detail = format!("bytes_written={bytes_written},schema={FLX_BACKUP_SCHEMA_VERSION}");
    match rt
        .audit_mutation(&actor, "backup_export", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({
                "state_version": sv,
                "path": path.to_string_lossy(),
                "bytes_written": bytes_written,
                "schema_version": FLX_BACKUP_SCHEMA_VERSION,
                "counts": counts,
            }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_backup_import(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "backup.import";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let (path, passphrase) = match parse_path_and_passphrase(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let bundle = match import_flx_backup_file(&path, &passphrase) {
        Ok(b) => b,
        Err(err) => {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("backup", &err.to_string()),
            );
        }
    };

    // Pre-validate all subscriptions before mutating any state.
    let mut restored_subs = Vec::with_capacity(bundle.subscriptions.len());
    for rec in &bundle.subscriptions {
        match rec.to_meta() {
            Ok(m) => restored_subs.push(m),
            Err(err) => return err_env(cat, loc, STEP, err),
        }
    }

    let counts = json!({
        "nodes": bundle.profile.nodes.len(),
        "rules": bundle.user_rules.len(),
        "subscriptions": restored_subs.len(),
        "remote_rulesets": bundle.rulesets.remote_sets.len(),
        "circles": bundle.circles.len(),
    });

    // 1. Atomically restore ControlPlane profile + user_rules + node_policies (disk-first).
    let sv = match rt
        .cp
        .restore_backup_state_with_context(
            &actor,
            bundle.profile,
            bundle.user_rules,
            bundle.node_policies,
            STEP,
            &ctx,
        )
        .await
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    // 2. Restore subscriptions.json.
    {
        let mut sub_guard = rt.subscriptions.write().await;
        let path_opt = rt.subscriptions_path.lock().ok().and_then(|g| g.clone());
        if let Some(ref sp) = path_opt
            && let Err(e) = save_subscriptions_atomic(sp, &restored_subs)
        {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("subscriptions", &e.to_string()),
            );
        }
        *sub_guard = restored_subs;
    }

    // 3. Restore rulesets.json & open-access.json.
    {
        let mut rs_guard = rt.v1.rulesets.write().await;
        let _ = rt.v1.persist_rulesets_if_configured(&bundle.rulesets);
        *rs_guard = bundle.rulesets;
    }
    {
        let mut oa_guard = rt.v1.open_access.write().await;
        let _ = rt.v1.persist_open_access_if_configured(&bundle.open_access);
        *oa_guard = bundle.open_access;
    }

    // 4. Restore circles metadata (create missing non-personal circles + toggle enabled state).
    {
        let mut circles = rt.wave31.circles.write().await;
        for c in &bundle.circles {
            if c.circle_id != flx_mesh::PERSONAL_CIRCLE_ID
                && circles
                    .list_circles()
                    .iter()
                    .all(|ex| ex.circle_id != c.circle_id)
            {
                let _ = circles.create_circle(&c.circle_id, &c.display_name, &actor);
            }
            let _ = circles.toggle_circle(&c.circle_id, c.enabled, &actor);
        }
    }

    // 5. Restore self-device mesh settings (`shields_up`, exit node, subnet CIDRs, custom relay).
    {
        let mut mesh = rt.mesh.write().await;
        let patch = flx_mesh::MeshDevicePatch {
            name: (!bundle.mesh_identity.self_device_name.trim().is_empty())
                .then(|| bundle.mesh_identity.self_device_name.clone()),
            allow_exit_node: Some(bundle.mesh_identity.allow_exit_node),
            share_local_subnet: Some(bundle.mesh_identity.share_local_subnet),
            subnet_cidrs: Some(bundle.mesh_identity.subnet_cidrs.clone()),
            shields_up: Some(bundle.mesh_identity.shields_up),
            ..Default::default()
        };
        let _ = mesh.update_device_profile("self", patch);
        let _ = mesh.set_custom_relay(bundle.mesh_identity.custom_relay_url.as_deref(), None);
    }

    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "restored": true,
            "schema_version": bundle.schema_version,
            "counts": counts,
        }),
    )
}
