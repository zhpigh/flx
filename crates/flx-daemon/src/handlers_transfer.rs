//! Wave 15A `sovereign.transfer.v1` JSON-RPC 2.0 handlers:
//! `transfer.offer`, `transfer.resume`, and `transfer.status`.
//!
//! Enforces:
//! - L-010 fail-closed taint isolation, RSI #06 zero-trust DTO validation, RSI #10 path/dry_run guards.
//! - P2-1: `u32::try_from` fail-closed `chunk_size_bytes` parsing (zero `u64 as u32` truncation).
//! - P2-2: Duplicate `transfer_id` & capacity re-check under write lock + rollback on audit failure.
//! - P2-3: `tokio::task::spawn_blocking` offload for streaming disk manifest hashing.

use flx_core::cjson as json;
use flx_core::{Actor, GuardrailError, PlaneContext};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_mesh::{
    ChunkBitmap, SOVEREIGN_TRANSFER_SCHEMA_V1, TransferCarrier, TransferState, build_resume_plan,
};
use serde_json::Value;

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::{invalid_arg_env, param_str, reject_untrusted_env};
use crate::handlers_wave63_transfer::{handle_transfer_pipe_offer, handle_transfer_single_status};
use crate::runtime::DaemonRuntime;
use crate::transfer_pipe::rpc_parse::{is_wave63_pipe_offer, parse_status_transfer_id};
use crate::transfer_runtime::{
    MAX_TRACKED_TRANSFERS, TrackedTransfer, build_offer_manifest, reject_bare_host_path,
};

async fn check_transfer_auth(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    p: &Value,
    deny_msg: &'static str,
) -> Result<(Actor, PlaneContext), Box<ResponseEnvelope>> {
    let actor = parse_actor(p);
    let ctx = parse_plane_context(p).map_err(|e| Box::new(err_env(cat, loc, step, e)))?;
    if ctx.trust.is_untrusted() {
        return Err(Box::new(
            reject_untrusted_env(rt, cat, loc, &actor, (step, step), deny_msg, &ctx).await,
        ));
    }
    Ok((actor, ctx))
}

pub(crate) async fn handle_transfer_offer(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match check_transfer_auth(
        rt,
        catalog,
        locale_pref,
        "transfer.offer",
        p,
        "untrusted_external cannot offer transfers",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    if is_wave63_pipe_offer(p) {
        return handle_transfer_pipe_offer(rt, catalog, locale_pref, &actor, &ctx, p).await;
    }
    if let Err(err) = reject_bare_host_path(p) {
        return err_env(catalog, locale_pref, "transfer.offer", err);
    }
    let dry_run = p.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
    let existing_ids = rt.transfer.known_transfer_ids().await;
    let manifest = match build_offer_manifest(&rt.transfer, p, &ctx, &existing_ids).await {
        Ok(m) => m,
        Err(err) => return err_env(catalog, locale_pref, "transfer.offer", err),
    };

    let skip = manifest.chunk_bitmap.is_complete() && manifest.chunk_count > 0;
    let plan = build_resume_plan(
        &manifest,
        manifest.chunk_bitmap.clone(),
        manifest.carrier,
        skip,
    );
    if dry_run {
        let st = rt.cp.status().await;
        return ok_env(
            catalog,
            locale_pref,
            "transfer.offer",
            json!({
                "state_version": st.state_version,
                "dry_run": true,
                "transfer_id": manifest.transfer_id,
                "manifest": manifest,
                "resume_plan": plan,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &st.state_version.to_string())]),
        );
    }

    // P2-2: Re-check duplicate transfer_id and capacity atomically under the write lock.
    {
        let mut sessions = rt.transfer.sessions.write().await;
        if sessions.contains_key(&manifest.transfer_id) {
            return invalid_arg_env(
                catalog,
                locale_pref,
                "transfer.offer",
                "DUPLICATE_TRANSFER_ID",
                "duplicate transfer_id",
            );
        }
        if sessions.len() >= MAX_TRACKED_TRANSFERS {
            return invalid_arg_env(
                catalog,
                locale_pref,
                "transfer.offer",
                "sessions",
                "maximum tracked transfers reached",
            );
        }
        sessions.insert(
            manifest.transfer_id.clone(),
            TrackedTransfer {
                manifest: manifest.clone(),
                state: if skip {
                    TransferState::SkippedZeroBytes
                } else {
                    TransferState::Offered
                },
                skip_zero_bytes: skip,
                owner_actor: actor.actor_id(),
            },
        );
    }
    let detail = format!(
        "transfer_id={},carrier={},total_bytes={},chunks={}",
        manifest.transfer_id,
        manifest.carrier.as_str(),
        manifest.total_bytes,
        manifest.chunk_count
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "transfer_offer", "transfer.offer", detail, &ctx)
        .await
    {
        Ok(ver) => ok_env(
            catalog,
            locale_pref,
            "transfer.offer",
            json!({
                "state_version": ver,
                "dry_run": false,
                "transfer_id": manifest.transfer_id,
                "manifest": manifest,
                "resume_plan": plan,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &ver.to_string())]),
        ),
        Err(err) => {
            // P2-2 rollback: remove uncommitted session if audit recording fails.
            rt.transfer
                .sessions
                .write()
                .await
                .remove(&manifest.transfer_id);
            err_env(catalog, locale_pref, "transfer.offer", err)
        }
    }
}

pub(crate) async fn handle_transfer_resume(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match check_transfer_auth(
        rt,
        catalog,
        locale_pref,
        "transfer.resume",
        p,
        "untrusted_external cannot resume transfers",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    if let Err(err) = reject_bare_host_path(p) {
        return err_env(catalog, locale_pref, "transfer.resume", err);
    }
    let Some(tid) = param_str(p, "transfer_id").filter(|s| flx_core::is_valid_identifier_slug(s))
    else {
        return invalid_arg_env(
            catalog,
            locale_pref,
            "transfer.resume",
            "transfer_id",
            "missing or invalid transfer_id slug",
        );
    };
    let dry_run = p.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
    let next_carrier = match param_str(p, "carrier") {
        Some(raw) => match TransferCarrier::parse(raw) {
            Ok(c) => Some(c),
            Err(e) => {
                return invalid_arg_env(
                    catalog,
                    locale_pref,
                    "transfer.resume",
                    e.error_code(),
                    &e.to_string(),
                );
            }
        },
        None => None,
    };

    let mut sessions = rt.transfer.sessions.write().await;
    let caller_id = actor.actor_id();
    let Some(tracked) = sessions
        .get_mut(tid)
        .filter(|t| actor.is_human() || t.owner_actor == caller_id)
    else {
        return err_env(
            catalog,
            locale_pref,
            "transfer.resume",
            GuardrailError::not_found(tid),
        );
    };
    if tracked.state == TransferState::Finalizing {
        return invalid_arg_env(
            catalog,
            locale_pref,
            "transfer.resume",
            "state",
            "cannot resume transfer while finalizing",
        );
    }

    let mut merged_bm = tracked.manifest.chunk_bitmap.clone();
    if let Some(bm_raw) = param_str(p, "chunk_bitmap") {
        let peer_bm = match ChunkBitmap::from_base64url(bm_raw, tracked.manifest.chunk_count) {
            Ok(b) => b,
            Err(e) => {
                return invalid_arg_env(
                    catalog,
                    locale_pref,
                    "transfer.resume",
                    e.error_code(),
                    &e.to_string(),
                );
            }
        };
        if let Err(e) = merged_bm.merge_verified(&peer_bm) {
            return invalid_arg_env(
                catalog,
                locale_pref,
                "transfer.resume",
                e.error_code(),
                &e.to_string(),
            );
        }
    }

    let eff_carrier = next_carrier.unwrap_or(tracked.manifest.carrier);
    let skip_zero = merged_bm.is_complete() && tracked.manifest.chunk_count > 0;
    let plan = build_resume_plan(&tracked.manifest, merged_bm.clone(), eff_carrier, skip_zero);
    if dry_run {
        drop(sessions);
        let st = rt.cp.status().await;
        return ok_env(
            catalog,
            locale_pref,
            "transfer.resume",
            json!({
                "state_version": st.state_version,
                "dry_run": true,
                "transfer_id": tid,
                "resume_plan": plan,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &st.state_version.to_string())]),
        );
    }

    let prev_snapshot = tracked.clone();
    tracked.manifest.carrier = eff_carrier;
    tracked.manifest.chunk_bitmap = merged_bm;
    tracked.skip_zero_bytes = skip_zero;
    tracked.state = if skip_zero {
        TransferState::SkippedZeroBytes
    } else {
        TransferState::InProgress
    };
    drop(sessions);

    let detail = format!(
        "transfer_id={tid},carrier={},completed={},missing={}",
        eff_carrier.as_str(),
        plan.completed_chunks,
        plan.missing_chunks.len()
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "transfer_resume", "transfer.resume", detail, &ctx)
        .await
    {
        Ok(ver) => ok_env(
            catalog,
            locale_pref,
            "transfer.resume",
            json!({
                "state_version": ver,
                "dry_run": false,
                "transfer_id": tid,
                "resume_plan": plan,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &ver.to_string())]),
        ),
        Err(err) => {
            rt.transfer
                .sessions
                .write()
                .await
                .insert(tid.to_string(), prev_snapshot);
            err_env(catalog, locale_pref, "transfer.resume", err)
        }
    }
}

pub(crate) async fn handle_transfer_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, _) = match check_transfer_auth(
        rt,
        catalog,
        locale_pref,
        "transfer.status",
        p,
        "untrusted_external cannot inspect transfers",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let transfer_id = match parse_status_transfer_id(p) {
        Ok(id) => id,
        Err(err) => return err_env(catalog, locale_pref, "transfer.status", err),
    };
    if let Some(tid) = transfer_id {
        return handle_transfer_single_status(rt, catalog, locale_pref, &actor, &tid).await;
    }
    let st = rt.cp.status().await;
    let owner_filter = (!actor.is_human()).then(|| actor.actor_id());
    let transfers = rt
        .transfer
        .status_views_for_actor(owner_filter.as_deref())
        .await;
    let web_share = rt.transfer.web_share_status().await;
    let (pipe_active_count, pipe_history_count) = rt.transfer_pipe.summary_counts().await;
    ok_env(
        catalog,
        locale_pref,
        "transfer.status",
        json!({
            "state_version": st.state_version,
            "schema_version": SOVEREIGN_TRANSFER_SCHEMA_V1,
            "sandbox_configured": rt.transfer.sandbox_root().is_some(),
            "transfers_count": transfers.len(),
            "transfers": transfers,
            "web_share": web_share,
            "qos_bulk_yields": rt.transfer.qos_arbiter.bulk_yields(),
            "pipe_active_count": pipe_active_count,
            "pipe_history_count": pipe_history_count,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}
