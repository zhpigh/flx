//! Wave 18A 3-state sovereign mesh peer lifecycle RPCs (`mesh.disconnect`, `mesh.reconnect`,
//! `mesh.forget`) unified into one compact async state machine.

use flx_core::cjson as json;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave18_pair::{now_unix_secs, require_human_trusted};
use crate::runtime::DaemonRuntime;

/// Op `0` = `mesh.disconnect`, `1` = `mesh.reconnect`, `2` = `mesh.forget`.
pub(crate) async fn handle_mesh_peer_lifecycle(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    let (step, action) = match op {
        0 => ("mesh.disconnect", "mesh_disconnect"),
        1 => ("mesh.reconnect", "mesh_reconnect"),
        _ => ("mesh.forget", "mesh_forget"),
    };
    let (actor, ctx) = match require_human_trusted(rt, step, p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, step, err),
    };
    let Some(peer_id) =
        crate::handlers_util::param_str(p, "peer_id").filter(|s| flx_core::is_valid_peer_id(s))
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            step,
            "peer_id",
            "missing or invalid peer_id slug",
        );
    };
    let peer = {
        let mut mesh = rt.mesh.write().await;
        let res = match op {
            0 => mesh.disconnect_trusted_peer(peer_id, now_unix_secs()),
            1 => mesh.reconnect_trusted_peer(peer_id, now_unix_secs()),
            _ => mesh.forget_trusted_peer(peer_id),
        };
        match res {
            Ok(v) => v,
            Err(err) => return err_env(catalog, locale_pref, step, err),
        }
    };
    let mut revoked_sub_grants = 0usize;
    if op == 2 {
        revoked_sub_grants = {
            let mut store = rt.wave18.sub_share.write().await;
            let count = store.revoke_all_for_peer(&peer.peer_id, now_unix_secs());
            let _ = rt.wave18.persist_sub_share_if_configured(&store);
            count
        };
        let _ = rt.sync_pipe.revoke_peer(&peer.peer_id).await;
        let _ = rt.transfer_pipe.revoke_peer(&peer.peer_id).await;
        let _ = rt.stream_pipe.revoke_peer(&peer.peer_id).await;
        let _ = rt.wave31.mesh_path.write().await.revoke_peer(&peer.peer_id);
        let circles = rt.wave31.circles.read().await;
        let mut fo = rt.wave31.exit_failover.write().await;
        for c in circles.list_circles() {
            let _ = fo.revoke_exit_node(&c.circle_id, &peer.peer_id, &actor);
        }
    }
    let detail = match op {
        0 => format!("peer_fp={},trust_retained=true", peer.pubkey_fingerprint),
        1 => format!("peer_fp={},rescan_required=false", peer.pubkey_fingerprint),
        _ => format!(
            "peer_fp={},revoked_sub_grants={revoked_sub_grants}",
            peer.pubkey_fingerprint
        ),
    };
    match rt.audit_mutation(&actor, action, step, detail, &ctx).await {
        Ok(sv) => {
            let facts = match op {
                0 => json!({ "state_version": sv, "peer": peer, "trust_retained": true }),
                1 => json!({ "state_version": sv, "peer": peer, "rescan_required": false }),
                _ => json!({
                    "state_version": sv,
                    "forgotten_peer": peer,
                    "revoked_sub_grants": revoked_sub_grants,
                }),
            };
            ok_connected(catalog, locale_pref, step, sv, facts)
        }
        Err(err) => err_env(catalog, locale_pref, step, err),
    }
}
