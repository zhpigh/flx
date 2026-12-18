//! Wave 18A 3-state sovereign mesh peer lifecycle RPCs:
//! `mesh.disconnect`, `mesh.reconnect`, and `mesh.forget` (Human-only + L-010 taint guards).

use flx_core::cjson as json;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave18_pair::{now_unix_secs, require_human_trusted};
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_mesh_disconnect(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "mesh.disconnect", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "mesh.disconnect", err),
    };
    let Some(peer_id) =
        crate::handlers_util::param_str(p, "peer_id").filter(|s| flx_core::is_valid_peer_id(s))
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.disconnect",
            "peer_id",
            "missing or invalid peer_id slug",
        );
    };
    let peer = {
        let mut mesh = rt.mesh.write().await;
        match mesh.disconnect_trusted_peer(peer_id, now_unix_secs()) {
            Ok(v) => v,
            Err(err) => return err_env(catalog, locale_pref, "mesh.disconnect", err),
        }
    };
    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "mesh_disconnect",
            "mesh.disconnect",
            format!("peer_fp={},trust_retained=true", peer.pubkey_fingerprint),
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "mesh.disconnect",
            state_version,
            json!({
                "state_version": state_version,
                "peer": peer,
                "trust_retained": true,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "mesh.disconnect", err),
    }
}

pub(crate) async fn handle_mesh_reconnect(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "mesh.reconnect", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "mesh.reconnect", err),
    };
    let Some(peer_id) =
        crate::handlers_util::param_str(p, "peer_id").filter(|s| flx_core::is_valid_peer_id(s))
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.reconnect",
            "peer_id",
            "missing or invalid peer_id slug",
        );
    };
    let peer = {
        let mut mesh = rt.mesh.write().await;
        match mesh.reconnect_trusted_peer(peer_id, now_unix_secs()) {
            Ok(v) => v,
            Err(err) => return err_env(catalog, locale_pref, "mesh.reconnect", err),
        }
    };
    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "mesh_reconnect",
            "mesh.reconnect",
            format!("peer_fp={},rescan_required=false", peer.pubkey_fingerprint),
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "mesh.reconnect",
            state_version,
            json!({
                "state_version": state_version,
                "peer": peer,
                "rescan_required": false,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "mesh.reconnect", err),
    }
}

pub(crate) async fn handle_mesh_forget(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "mesh.forget", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "mesh.forget", err),
    };
    let Some(peer_id) =
        crate::handlers_util::param_str(p, "peer_id").filter(|s| flx_core::is_valid_peer_id(s))
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.forget",
            "peer_id",
            "missing or invalid peer_id slug",
        );
    };
    let peer = {
        let mut mesh = rt.mesh.write().await;
        match mesh.forget_trusted_peer(peer_id) {
            Ok(v) => v,
            Err(err) => return err_env(catalog, locale_pref, "mesh.forget", err),
        }
    };
    let revoked_sub_grants = {
        let mut store = rt.wave18.sub_share.write().await;
        let count = store.revoke_all_for_peer(&peer.peer_id, now_unix_secs());
        let _ = rt.wave18.persist_sub_share_if_configured(&store);
        count
    };
    let _ = rt.sync_pipe.revoke_peer(&peer.peer_id).await;
    let _ = rt.transfer_pipe.revoke_peer(&peer.peer_id).await;
    let _ = rt.stream_pipe.revoke_peer(&peer.peer_id).await;
    let _ = rt.wave31.mesh_path.write().await.revoke_peer(&peer.peer_id);
    {
        let circles = rt.wave31.circles.read().await;
        let mut fo = rt.wave31.exit_failover.write().await;
        for c in circles.list_circles() {
            let _ = fo.revoke_exit_node(&c.circle_id, &peer.peer_id, &actor);
        }
    }
    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "mesh_forget",
            "mesh.forget",
            format!(
                "peer_fp={},revoked_sub_grants={revoked_sub_grants}",
                peer.pubkey_fingerprint
            ),
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "mesh.forget",
            state_version,
            json!({
                "state_version": state_version,
                "forgotten_peer": peer,
                "revoked_sub_grants": revoked_sub_grants,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "mesh.forget", err),
    }
}
