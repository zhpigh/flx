//! Wave 15A `sovereign.transfer.v1` JSON-RPC 2.0 handlers:
//! `transfer.offer`, `transfer.resume`, and `transfer.status`.
//!
//! Enforces:
//! - L-010 fail-closed taint isolation, RSI #06 zero-trust DTO validation, RSI #10 path/dry_run guards.
//! - P2-1: `u32::try_from` fail-closed `chunk_size_bytes` parsing (zero `u64 as u32` truncation).
//! - P2-2: Duplicate `transfer_id` & capacity re-check under write lock + rollback on audit failure.
//! - P2-3: `tokio::task::spawn_blocking` offload for streaming disk manifest hashing.

use std::collections::HashSet;

use flx_core::{GuardrailError, PlaneContext, QosClass};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_mesh::{
    ChunkBitmap, SOVEREIGN_TRANSFER_SCHEMA_V1, TransferCarrier, TransferManifest, TransferState,
    UntrustedTransferManifestDto, build_manifest_from_sandbox_file, build_resume_plan,
};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::runtime::DaemonRuntime;
use crate::transfer_runtime::{
    MAX_TRACKED_TRANSFERS, TrackedTransfer, generate_transfer_id, parse_chunk_size_bytes,
    reject_bare_host_path,
};

async fn build_offer_manifest(
    rt: &DaemonRuntime,
    p: &Value,
    ctx: &PlaneContext,
    existing_ids: &HashSet<String>,
) -> Result<TransferManifest, GuardrailError> {
    if let Some(mval) = p.get("manifest") {
        let dto: UntrustedTransferManifestDto = serde_json::from_value(mval.clone())
            .map_err(|e| GuardrailError::invalid_argument("manifest", &e.to_string()))?;
        return dto
            .into_validated_manifest(Some(existing_ids))
            .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()));
    }
    if let Some(rel) = p.get("rel_path").and_then(Value::as_str) {
        let root = rt.transfer.sandbox_root().ok_or_else(|| {
            GuardrailError::invalid_argument("sandbox_root", "transfer sandbox not configured")
        })?;
        let tid = p
            .get("transfer_id")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(generate_transfer_id);
        if existing_ids.contains(&tid) {
            return Err(GuardrailError::invalid_argument(
                "DUPLICATE_TRANSFER_ID",
                "duplicate transfer_id",
            ));
        }
        let csize = parse_chunk_size_bytes(p)?;
        let carrier_raw = p
            .get("carrier")
            .and_then(Value::as_str)
            .unwrap_or("lan_wifi");
        let carrier = TransferCarrier::parse(carrier_raw)
            .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()))?;
        let qos = ctx.qos_class.unwrap_or(QosClass::Bulk);
        let rel_owned = rel.to_string();
        let (m, _) = tokio::task::spawn_blocking(move || {
            build_manifest_from_sandbox_file(&root, &rel_owned, &tid, csize, carrier, qos)
        })
        .await
        .map_err(|e| GuardrailError::invalid_argument("manifest", &e.to_string()))?
        .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()))?;
        return Ok(m);
    }
    Err(GuardrailError::invalid_argument(
        "manifest",
        "provide manifest or sandboxed rel_path",
    ))
}

pub(crate) async fn handle_transfer_offer(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "transfer.offer", err),
    };
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "transfer.offer",
                "transfer.offer",
                "untrusted_external cannot offer transfers",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "transfer.offer", err);
    }
    if let Err(err) = reject_bare_host_path(p) {
        return err_env(catalog, locale_pref, "transfer.offer", err);
    }
    let dry_run = p.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
    let existing_ids = rt.transfer.known_transfer_ids().await;
    let manifest = match build_offer_manifest(rt, p, &ctx, &existing_ids).await {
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
            return err_env(
                catalog,
                locale_pref,
                "transfer.offer",
                GuardrailError::invalid_argument("DUPLICATE_TRANSFER_ID", "duplicate transfer_id"),
            );
        }
        if sessions.len() >= MAX_TRACKED_TRANSFERS {
            return err_env(
                catalog,
                locale_pref,
                "transfer.offer",
                GuardrailError::invalid_argument("sessions", "maximum tracked transfers reached"),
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
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "transfer.resume", err),
    };
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "transfer.resume",
                "transfer.resume",
                "untrusted_external cannot resume transfers",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "transfer.resume", err);
    }
    if let Err(err) = reject_bare_host_path(p) {
        return err_env(catalog, locale_pref, "transfer.resume", err);
    }
    let Some(tid) = p.get("transfer_id").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "transfer.resume",
            GuardrailError::invalid_argument("transfer_id", "missing transfer_id"),
        );
    };
    let dry_run = p.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
    let next_carrier = match p.get("carrier").and_then(Value::as_str) {
        Some(raw) => match TransferCarrier::parse(raw) {
            Ok(c) => Some(c),
            Err(e) => {
                return err_env(
                    catalog,
                    locale_pref,
                    "transfer.resume",
                    GuardrailError::invalid_argument(e.error_code(), &e.to_string()),
                );
            }
        },
        None => None,
    };

    let mut sessions = rt.transfer.sessions.write().await;
    let Some(tracked) = sessions.get_mut(tid) else {
        return err_env(
            catalog,
            locale_pref,
            "transfer.resume",
            GuardrailError::not_found(tid),
        );
    };
    if tracked.state == TransferState::Finalizing {
        return err_env(
            catalog,
            locale_pref,
            "transfer.resume",
            GuardrailError::invalid_argument("state", "cannot resume transfer while finalizing"),
        );
    }

    let mut merged_bm = tracked.manifest.chunk_bitmap.clone();
    if let Some(bm_raw) = p.get("chunk_bitmap").and_then(Value::as_str) {
        let peer_bm = match ChunkBitmap::from_base64url(bm_raw, tracked.manifest.chunk_count) {
            Ok(b) => b,
            Err(e) => {
                return err_env(
                    catalog,
                    locale_pref,
                    "transfer.resume",
                    GuardrailError::invalid_argument(e.error_code(), &e.to_string()),
                );
            }
        };
        if let Err(e) = merged_bm.merge_verified(&peer_bm) {
            return err_env(
                catalog,
                locale_pref,
                "transfer.resume",
                GuardrailError::invalid_argument(e.error_code(), &e.to_string()),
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
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "transfer.status", err);
    }
    let st = rt.cp.status().await;
    let transfers = rt.transfer.status_views().await;
    let web_share = rt.transfer.web_share_status().await;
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
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}
