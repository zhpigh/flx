//! Wave 18A sovereign subscription sharing RPCs:
//! - `mesh.sub_summaries`: redacted (`group`, `node_count`) summaries for paired peers (0 URL/Token/password)
//! - `mesh.sub_sync_request`: requester initiates sync request (`is_own_device` auto-sync eligible)
//! - `mesh.sub_sync_respond`: Human-only owner approval (`nodes_only` | `full` | `reject`)
//! - `mesh.sub_sync_revoke`: Human-only instant grant revocation & delivered-record cleanup

use flx_core::{GuardrailError, SubShareMode};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{PeerLifecycleState, TrustedPeerView};
use serde_json::{Value, json};

use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::ok_connected;
use crate::handlers_wave18_pair::{now_unix_secs, require_human_trusted};
use crate::runtime::DaemonRuntime;

async fn require_connected_peer(
    rt: &DaemonRuntime,
    method: &'static str,
    p: &Value,
) -> Result<TrustedPeerView, GuardrailError> {
    let peer_id = crate::handlers_util::param_str(p, "peer_id")
        .filter(|s| flx_core::is_valid_peer_id(s))
        .ok_or_else(|| {
            GuardrailError::invalid_argument("peer_id", "missing or invalid paired peer_id slug")
        })?;
    let peer = rt
        .mesh
        .read()
        .await
        .sovereign
        .trusted_peer(peer_id)
        .ok_or_else(|| {
            GuardrailError::unauthorized(method, "peer_id is not a trusted paired device")
        })?;
    if peer.lifecycle_state != PeerLifecycleState::Connected {
        return Err(GuardrailError::conflict(
            "disconnected peer cannot access subscription sync",
        ));
    }
    Ok(peer)
}

pub(crate) async fn handle_mesh_sub_summaries(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "mesh.sub_summaries", err),
    };
    if ctx.trust.is_untrusted() {
        return crate::handlers_util::reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("mesh.sub_summaries", "mesh.sub_summaries"),
            "untrusted_external cannot probe paired peers or subscription summaries",
            &ctx,
        )
        .await;
    }
    let peer = match require_connected_peer(rt, "mesh.sub_summaries", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "mesh.sub_summaries", err),
    };
    let subs = rt.subscriptions.read().await.clone();
    let nodes = rt.cp.list_nodes().await;
    let summaries = rt.wave18.sub_share.read().await.build_summaries(
        &subs,
        &nodes,
        &peer.peer_id,
        peer.is_own_device,
    );
    let state_version = rt.cp.status().await.state_version;
    ok_connected(
        catalog,
        locale_pref,
        "mesh.sub_summaries",
        state_version,
        json!({
            "state_version": state_version,
            "peer_id": peer.peer_id,
            "is_own_device": peer.is_own_device,
            "auto_sync_enabled": peer.is_own_device,
            "count": summaries.len(),
            "summaries": summaries,
            "redacted": true,
        }),
    )
}

pub(crate) async fn handle_mesh_sub_sync_request(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "mesh.sub_sync_request", err),
    };
    if ctx.trust.is_untrusted() {
        return crate::handlers_util::reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("mesh.sub_sync_request", "mesh.sub_sync_request"),
            "untrusted_external cannot request subscription sync",
            &ctx,
        )
        .await;
    }
    let peer = match require_connected_peer(rt, "mesh.sub_sync_request", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "mesh.sub_sync_request", err),
    };
    let Some(group) = crate::handlers_util::param_str(p, "group")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.sub_sync_request",
            "group",
            "missing subscription group",
        );
    };

    let now = now_unix_secs();
    let auto_sync_requested = p.get("auto_sync").and_then(Value::as_bool).unwrap_or(false);
    let (req_view, auto_delivery) = {
        let mut store = rt.wave18.sub_share.write().await;
        let req_view = match store.create_request(&peer.peer_id, group, peer.is_own_device, now) {
            Ok(v) => v,
            Err(err) => return err_env(catalog, locale_pref, "mesh.sub_sync_request", err),
        };
        let auto_delivery = if peer.is_own_device && auto_sync_requested {
            let subs = rt.subscriptions.read().await.clone();
            let nodes = rt.cp.list_nodes().await;
            let seal_key = rt.mesh.read().await.sovereign.derive_sub_share_seal_key();
            match store.respond_request(
                &req_view.request_id,
                SubShareMode::Full,
                &subs,
                &nodes,
                &seal_key,
                now,
            ) {
                Ok(d) => Some(d),
                Err(err) => return err_env(catalog, locale_pref, "mesh.sub_sync_request", err),
            }
        } else {
            None
        };
        if let Err(e) = rt.wave18.persist_sub_share_if_configured(&store) {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "mesh.sub_sync_request",
                "persist",
                &e,
            );
        }
        (req_view, auto_delivery)
    };

    let detail = format!(
        "request_id={},peer_fp={},group={},own_device={}",
        req_view.request_id, peer.pubkey_fingerprint, group, peer.is_own_device
    );
    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "mesh_sub_sync_request",
            "mesh.sub_sync_request",
            detail,
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "mesh.sub_sync_request",
            state_version,
            json!({
                "state_version": state_version,
                "request": auto_delivery.as_ref().map(|d| &d.request).unwrap_or(&req_view),
                "auto_synced": auto_delivery.is_some(),
                "delivery": auto_delivery,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "mesh.sub_sync_request", err),
    }
}

pub(crate) async fn handle_mesh_sub_sync_respond(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "mesh.sub_sync_respond", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "mesh.sub_sync_respond", err),
    };
    let Some(request_id) = crate::handlers_util::param_str(p, "request_id")
        .map(str::trim)
        .filter(|s| flx_core::is_valid_identifier_slug(s))
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.sub_sync_respond",
            "request_id",
            "missing or invalid request_id slug",
        );
    };
    let Some(mode) = crate::handlers_util::param_str(p, "mode").and_then(SubShareMode::parse)
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.sub_sync_respond",
            "mode",
            "mode must be nodes_only, full, or reject",
        );
    };

    let subs = rt.subscriptions.read().await.clone();
    let nodes = rt.cp.list_nodes().await;
    let seal_key = rt.mesh.read().await.sovereign.derive_sub_share_seal_key();
    let delivery = {
        let mut store = rt.wave18.sub_share.write().await;
        let res = match store.respond_request(
            request_id,
            mode,
            &subs,
            &nodes,
            &seal_key,
            now_unix_secs(),
        ) {
            Ok(d) => d,
            Err(err) => return err_env(catalog, locale_pref, "mesh.sub_sync_respond", err),
        };
        if let Err(e) = rt.wave18.persist_sub_share_if_configured(&store) {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "mesh.sub_sync_respond",
                "persist",
                &e,
            );
        }
        res
    };

    let detail = format!(
        "request_id={},mode={},delivered_nodes={},url_stripped={}",
        request_id,
        mode.as_str(),
        delivery.delivered_nodes.len(),
        delivery.url_stripped
    );
    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "mesh_sub_sync_respond",
            "mesh.sub_sync_respond",
            detail,
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "mesh.sub_sync_respond",
            state_version,
            json!({
                "state_version": state_version,
                "delivery": delivery,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "mesh.sub_sync_respond", err),
    }
}

pub(crate) async fn handle_mesh_sub_sync_revoke(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "mesh.sub_sync_revoke", p).await {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "mesh.sub_sync_revoke", err),
    };
    let grant_id = crate::handlers_util::param_str(p, "grant_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(gid) = grant_id
        && !flx_core::is_valid_identifier_slug(gid)
    {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.sub_sync_revoke",
            "grant_id",
            "invalid grant_id slug",
        );
    }
    let peer_id = crate::handlers_util::param_str(p, "peer_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(pid) = peer_id
        && !flx_core::is_valid_peer_id(pid)
    {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mesh.sub_sync_revoke",
            "peer_id",
            "invalid peer_id slug",
        );
    }
    let group = crate::handlers_util::param_str(p, "group")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let outcome = {
        let mut store = rt.wave18.sub_share.write().await;
        let out = match store.revoke(grant_id, peer_id, group, now_unix_secs()) {
            Ok(v) => v,
            Err(err) => return err_env(catalog, locale_pref, "mesh.sub_sync_revoke", err),
        };
        if let Err(e) = rt.wave18.persist_sub_share_if_configured(&store) {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "mesh.sub_sync_revoke",
                "persist",
                &e,
            );
        }
        out
    };
    let detail = format!(
        "revoked_grants={},cleared_nodes={}",
        outcome.revoked_grant_ids.len(),
        outcome.cleared_delivered_nodes_count
    );
    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "mesh_sub_sync_revoke",
            "mesh.sub_sync_revoke",
            detail,
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "mesh.sub_sync_revoke",
            state_version,
            json!({
                "state_version": state_version,
                "revocation": outcome,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "mesh.sub_sync_revoke", err),
    }
}
