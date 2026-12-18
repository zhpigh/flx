//! Offer and accept state-transition helpers for `TransferPipeManager`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use constant_time_eq::constant_time_eq;
use flx_core::GuardrailError;
use flx_mesh::{ChunkBitmap, CircleManager, CircleView};
use tokio::sync::RwLock;

use crate::handlers_wave8::now_unix_ms;
use crate::sync_pipe::validate_peer_id;
use crate::transfer_runtime::generate_transfer_id;

use super::codec::{
    OfferMacFields, clamp_expires_at_ms, compute_offer_mac_input, sign_offer_mac,
    validate_transfer_geometry,
};
use super::fs_io::{self, inspect_source_file};
use super::state::{PipeSession, TransferPipeInner};
use super::types::{
    MAX_ACTIVE_TRANSFERS, PipeTransferState, TransferAcceptInput, TransferOfferInput,
    TransferSessionView, max_inflight_chunks_for_qos,
};

pub(super) fn unlink_all(paths: &[PathBuf]) {
    for p in paths {
        fs_io::remove_part_file_best_effort(p);
    }
}

pub(super) fn require_enabled_circle(
    circles: &CircleManager,
    circle_id: &str,
) -> Result<CircleView, GuardrailError> {
    let circle = circles
        .get_circle(circle_id)
        .ok_or_else(|| GuardrailError::not_found(circle_id))?;
    if !circle.enabled {
        return Err(GuardrailError::conflict(&format!(
            "circle '{circle_id}' is disabled"
        )));
    }
    Ok(circle)
}

pub(super) fn require_online_circle_peer(
    circle: &CircleView,
    peer_id: &str,
    step: &str,
    label: &str,
) -> Result<(), GuardrailError> {
    let Some(peer) = circle.peers.iter().find(|p| p.peer_id == peer_id) else {
        return Err(GuardrailError::unauthorized(
            step,
            &format!("{label} does not belong to circle"),
        ));
    };
    if !peer.online {
        return Err(GuardrailError::conflict(&format!("{label} is offline")));
    }
    Ok(())
}

pub(super) async fn build_verified_offer_session(
    circles: &RwLock<CircleManager>,
    local_peer_id: &str,
    owner_actor: &str,
    input: TransferOfferInput,
) -> Result<(PipeSession, u64), GuardrailError> {
    let local_id = validate_peer_id(local_peer_id, "local_peer_id")?;
    let sender_peer_id = input
        .sender_peer_id
        .clone()
        .unwrap_or_else(|| local_id.clone());
    // Fast fail-closed circle & peer pre-check before touching disk (`spawn_blocking`).
    {
        let c = circles.read().await;
        let circle = require_enabled_circle(&c, &input.circle_id)?;
        require_online_circle_peer(&circle, &input.peer_id, "transfer.offer", "target peer")?;
        if sender_peer_id != local_id {
            require_online_circle_peer(&circle, &sender_peer_id, "transfer.offer", "sender peer")?;
        }
    }

    let (file_name, total_bytes, file_sha256) = resolve_offer_metadata(&input).await?;
    let total_chunks = validate_transfer_geometry(total_bytes, input.chunk_size)?;
    let transfer_id = input.transfer_id.unwrap_or_else(generate_transfer_id);

    let now_ms = now_unix_ms();
    let raw_expires = input
        .expires_at_ms
        .unwrap_or_else(|| now_ms.saturating_add(input.ttl_secs.saturating_mul(1000)));
    let expires_at_ms = clamp_expires_at_ms(raw_expires, now_ms);
    if expires_at_ms <= now_ms {
        return Err(GuardrailError::conflict("transfer offer already expired"));
    }

    // Re-verify circle membership & MAC under a short read guard (never held across disk I/O).
    let offer_mac = {
        let c = circles.read().await;
        let circle = require_enabled_circle(&c, &input.circle_id)?;
        require_online_circle_peer(&circle, &input.peer_id, "transfer.offer", "target peer")?;
        if sender_peer_id != local_id {
            require_online_circle_peer(&circle, &sender_peer_id, "transfer.offer", "sender peer")?;
        }
        if let Some(provided_mac) = input.circle_mac {
            let mac_in = compute_offer_mac_input(&OfferMacFields {
                circle_id: &input.circle_id,
                transfer_id: &transfer_id,
                sender_peer_id: &sender_peer_id,
                peer_id: &input.peer_id,
                file_name: &file_name,
                file_sha256: &file_sha256,
                total_bytes,
                chunk_size: input.chunk_size,
                total_chunks,
                expires_at_ms: raw_expires,
            });
            if !c.verify_circle_frame(&input.circle_id, &mac_in, &provided_mac) {
                return Err(GuardrailError::unauthorized(
                    "transfer.offer",
                    "offer circle_mac verification failed",
                ));
            }
        } else if sender_peer_id != local_id {
            return Err(GuardrailError::unauthorized(
                "transfer.offer",
                "remote transfer offer requires circle_mac",
            ));
        }

        sign_offer_mac(
            &c,
            &OfferMacFields {
                circle_id: &input.circle_id,
                transfer_id: &transfer_id,
                sender_peer_id: &sender_peer_id,
                peer_id: &input.peer_id,
                file_name: &file_name,
                file_sha256: &file_sha256,
                total_bytes,
                chunk_size: input.chunk_size,
                total_chunks,
                expires_at_ms,
            },
        )?
    };
    let bitmap = ChunkBitmap::empty(total_chunks)
        .map_err(|e| GuardrailError::invalid_argument("chunk_size", &e.to_string()))?;

    Ok((
        PipeSession {
            transfer_id,
            circle_id: input.circle_id,
            peer_id: input.peer_id,
            sender_peer_id,
            owner_actor: owner_actor.to_string(),
            file_name,
            total_bytes,
            chunk_size: input.chunk_size,
            total_chunks,
            qos_class: input.qos_class,
            max_inflight_chunks: max_inflight_chunks_for_qos(input.qos_class),
            file_sha256,
            bitmap,
            received_bytes: 0,
            state: PipeTransferState::Offered,
            overwrite: false,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            expires_at_ms,
            offer_mac,
            dest: None,
            in_flight_chunks: BTreeSet::new(),
            accepting: false,
            finalizing: false,
            error_reason: None,
        },
        now_ms,
    ))
}

pub(super) fn insert_offer_under_lock(
    st: &mut TransferPipeInner,
    session: PipeSession,
    now_ms: u64,
) -> (Result<TransferSessionView, GuardrailError>, Vec<PathBuf>) {
    let stale = st.purge_expired(now_ms);
    if st.revoked_peers.contains(&session.peer_id)
        || st.revoked_peers.contains(&session.sender_peer_id)
    {
        return (
            Err(GuardrailError::unauthorized(
                "transfer.offer",
                "peer is revoked",
            )),
            stale,
        );
    }
    if st.has_transfer_id(&session.transfer_id) {
        return (
            Err(GuardrailError::invalid_argument(
                "transfer_id",
                "duplicate transfer_id",
            )),
            stale,
        );
    }
    if st.active.len() >= MAX_ACTIVE_TRANSFERS {
        return (
            Err(GuardrailError::conflict(&format!(
                "maximum active transfers ({MAX_ACTIVE_TRANSFERS}) reached"
            ))),
            stale,
        );
    }
    let view = session.to_view();
    st.active.insert(session.transfer_id.clone(), session);
    (Ok(view), stale)
}

async fn resolve_offer_metadata(
    input: &TransferOfferInput,
) -> Result<(String, u64, String), GuardrailError> {
    let Some(ref src) = input.source_path else {
        return Ok((
            input.file_name.clone().expect("validated file_name"),
            input.total_bytes.expect("validated total_bytes"),
            input.file_sha256.clone().expect("validated file_sha256"),
        ));
    };
    let src_owned = src.clone();
    let inspected = tokio::task::spawn_blocking(move || inspect_source_file(&src_owned))
        .await
        .map_err(|e| GuardrailError::conflict(&format!("source inspect task failed: {e}")))??;
    if let Some(tb) = input.total_bytes
        && tb != inspected.total_bytes
    {
        return Err(GuardrailError::invalid_argument(
            "total_bytes",
            "total_bytes does not match source_path file size",
        ));
    }
    if let Some(ref sha) = input.file_sha256
        && !constant_time_eq(sha.as_bytes(), inspected.file_sha256.as_bytes())
    {
        return Err(GuardrailError::invalid_argument(
            "file_sha256",
            "file_sha256 does not match source_path digest",
        ));
    }
    let name = input
        .file_name
        .clone()
        .unwrap_or_else(|| inspected.file_name.clone());
    Ok((name, inspected.total_bytes, inspected.file_sha256))
}

pub(super) fn prepare_accept_under_lock(
    st: &mut TransferPipeInner,
    circles: &CircleManager,
    owner_filter: Option<&str>,
    input: &TransferAcceptInput,
) -> Result<(String, String, Option<PathBuf>), GuardrailError> {
    let Some(s) = st.active.get(&input.transfer_id) else {
        return Err(GuardrailError::not_found(&input.transfer_id));
    };
    if !s.visible_to(owner_filter) {
        return Err(GuardrailError::not_found(&input.transfer_id));
    }
    if st.revoked_peers.contains(&s.peer_id) || st.revoked_peers.contains(&s.sender_peer_id) {
        return Err(GuardrailError::unauthorized(
            "transfer.accept",
            "transfer peer is revoked",
        ));
    }
    let circle = require_enabled_circle(circles, &s.circle_id)?;
    if !circle.peers.iter().any(|p| p.peer_id == s.peer_id) {
        return Err(GuardrailError::unauthorized(
            "transfer.accept",
            "transfer peer does not belong to circle",
        ));
    }
    let offer_in = compute_offer_mac_input(&OfferMacFields {
        circle_id: &s.circle_id,
        transfer_id: &s.transfer_id,
        sender_peer_id: &s.sender_peer_id,
        peer_id: &s.peer_id,
        file_name: &s.file_name,
        file_sha256: &s.file_sha256,
        total_bytes: s.total_bytes,
        chunk_size: s.chunk_size,
        total_chunks: s.total_chunks,
        expires_at_ms: s.expires_at_ms,
    });
    if !circles.verify_circle_frame(&s.circle_id, &offer_in, &s.offer_mac) {
        return Err(GuardrailError::unauthorized(
            "transfer.accept",
            "stored offer circle_mac verification failed",
        ));
    }
    if let Some(ref mac) = input.circle_mac
        && !constant_time_eq(mac, &s.offer_mac)
    {
        return Err(GuardrailError::unauthorized(
            "transfer.accept",
            "provided circle_mac does not match offer",
        ));
    }
    if s.accepting || s.finalizing {
        return Err(GuardrailError::conflict(
            "transfer is busy (accepting or finalizing)",
        ));
    }
    let s_mut = st.active.get_mut(&input.transfer_id).expect("active");
    s_mut.accepting = true;
    let existing_canon = s_mut.dest.as_ref().map(|d| d.canon_dest_dir.clone());
    Ok((
        s_mut.transfer_id.clone(),
        s_mut.file_name.clone(),
        existing_canon,
    ))
}
