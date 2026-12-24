//! Zero-mock regression tests for Wave 72 P2-3:
//! Verifies `in_flight_chunks` slots are 100% released when `spawn_blocking` returns `JoinError`
//! (e.g. task panic/cancellation) or when the enclosing future is dropped mid-flight.

use std::path::PathBuf;
use std::sync::Arc;

use flx_core::{Actor, GuardrailError, QosClass, VecSet};
use flx_i18n::ResponseCode;
use flx_mesh::{ChunkBitmap, CircleManager};
use tokio::sync::Mutex;

use super::chunk_ops::{
    ChunkPlan, InFlightChunkGuard, commit_chunk_under_lock, flatten_io_join,
    reserve_chunk_under_lock,
};
use super::codec::{ChunkMacFields, sha256_hex, sign_chunk_mac};
use super::fs_io::PreparedDestPaths;
use super::state::{PipeSession, TransferPipeInner};
use super::types::{PipeTransferState, TransferChunkInput};
use crate::handlers_wave8::now_unix_ms;

fn setup_single_slot_session() -> (
    CircleManager,
    Arc<Mutex<TransferPipeInner>>,
    u64,
    u64,
    Vec<u8>,
    String,
) {
    let mut circles = CircleManager::default();
    circles
        .add_peer(
            "personal",
            "peer-recv",
            "mac",
            &Actor::Human("owner".into()),
        )
        .unwrap();
    let now_ms = now_unix_ms();
    let exp = now_ms + 60_000;
    let dest = PreparedDestPaths {
        raw_dest_dir: PathBuf::from("/tmp"),
        canon_dest_dir: PathBuf::from("/tmp"),
        part_path: PathBuf::from("/tmp/.flx-part.xfer-guard.1"),
        final_path: PathBuf::from("/tmp/guard.bin"),
    };
    let mut inner = TransferPipeInner::default();
    inner.active.insert(
        "xfer-guard".into(),
        PipeSession {
            transfer_id: "xfer-guard".into(),
            circle_id: "personal".into(),
            peer_id: "peer-recv".into(),
            sender_peer_id: "peer-local".into(),
            owner_actor: "owner".into(),
            file_name: "guard.bin".into(),
            total_bytes: 128,
            chunk_size: 64,
            total_chunks: 2,
            qos_class: QosClass::Bulk,
            max_inflight_chunks: 1,
            file_sha256: sha256_hex(b"meta"),
            bitmap: ChunkBitmap::empty(2).unwrap(),
            received_bytes: 0,
            state: PipeTransferState::Active,
            overwrite: false,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            expires_at_ms: exp,
            offer_mac: [0u8; 32],
            dest: Some(dest),
            in_flight_chunks: VecSet::new(),
            accepting: false,
            finalizing: false,
            error_reason: None,
        },
    );
    let data = vec![0x42u8; 64];
    let csha = sha256_hex(&data);
    (
        circles,
        Arc::new(Mutex::new(inner)),
        now_ms,
        exp,
        data,
        csha,
    )
}

fn make_chunk(
    circles: &CircleManager,
    idx: u32,
    data: &[u8],
    csha: &str,
    exp: u64,
) -> TransferChunkInput {
    let offset = u64::from(idx) * (data.len() as u64);
    let mac = sign_chunk_mac(
        circles,
        &ChunkMacFields {
            circle_id: "personal",
            transfer_id: "xfer-guard",
            sender_peer_id: "peer-local",
            chunk_index: idx,
            offset,
            len: data.len() as u32,
            chunk_sha256: csha,
            expires_at_ms: exp,
        },
    )
    .unwrap();
    TransferChunkInput {
        transfer_id: "xfer-guard".into(),
        chunk_index: idx,
        offset,
        data: data.to_vec(),
        chunk_sha256: csha.to_string(),
        circle_mac: mac,
        sender_peer_id: Some("peer-local".into()),
        expires_at_ms: Some(exp),
    }
}

#[tokio::test]
async fn p2_3_inflight_chunk_slot_released_on_join_error_and_future_drop_guard() {
    let (circles, inner, now_ms, exp, data, csha) = setup_single_slot_session();
    let chunk0 = make_chunk(&circles, 0, &data, &csha, exp);
    let chunk1 = make_chunk(&circles, 1, &data, &csha, exp);

    // 1. Reserve chunk 0 (fills the single slot) and simulate real spawn_blocking panic -> JoinError.
    {
        let mut st = inner.lock().await;
        assert!(matches!(
            reserve_chunk_under_lock(
                &mut st,
                &circles,
                "peer-local",
                None,
                &chunk0,
                &csha,
                now_ms
            ),
            Ok(ChunkPlan::Write(_))
        ));
        let overflow = reserve_chunk_under_lock(
            &mut st,
            &circles,
            "peer-local",
            None,
            &chunk1,
            &csha,
            now_ms,
        )
        .unwrap_err();
        assert_eq!(overflow.code, ResponseCode::Conflict);
    }
    let mut guard = InFlightChunkGuard::new(Arc::clone(&inner), "xfer-guard".into(), 0);
    let join_res = tokio::task::spawn_blocking(|| -> Result<(), GuardrailError> {
        panic!("simulated blocking io panic");
    })
    .await;
    let write_res = flatten_io_join(join_res, "chunk io task failed");
    assert_eq!(write_res.as_ref().unwrap_err().code, ResponseCode::Conflict);
    {
        let mut st = inner.lock().await;
        let (post, _) = commit_chunk_under_lock(&mut st, "xfer-guard", 0, 0, 64, write_res);
        guard.disarm();
        assert_eq!(post.err().unwrap().code, ResponseCode::Conflict);
        assert!(
            st.active
                .get("xfer-guard")
                .unwrap()
                .in_flight_chunks
                .is_empty()
        );
    }

    // 2. Reserve chunk 0 again and drop InFlightChunkGuard WITHOUT disarming (simulating early
    //    return or future cancellation) -> RAII Drop must immediately release the slot.
    {
        let mut st = inner.lock().await;
        assert!(matches!(
            reserve_chunk_under_lock(
                &mut st,
                &circles,
                "peer-local",
                None,
                &chunk0,
                &csha,
                now_ms
            ),
            Ok(ChunkPlan::Write(_))
        ));
    }
    {
        let _drop_guard = InFlightChunkGuard::new(Arc::clone(&inner), "xfer-guard".into(), 0);
    }
    {
        let mut st = inner.lock().await;
        assert!(
            st.active
                .get("xfer-guard")
                .unwrap()
                .in_flight_chunks
                .is_empty()
        );
        assert!(matches!(
            reserve_chunk_under_lock(
                &mut st,
                &circles,
                "peer-local",
                None,
                &chunk1,
                &csha,
                now_ms
            ),
            Ok(ChunkPlan::Write(_))
        ));
    }

    // 3. Contended mutex Drop fallback: drop guard while lock is held -> spawned cleanup releases it.
    {
        let _held = inner.lock().await;
        let _drop_guard = InFlightChunkGuard::new(Arc::clone(&inner), "xfer-guard".into(), 1);
        drop(_drop_guard);
    }
    for _ in 0..20 {
        if inner
            .lock()
            .await
            .active
            .get("xfer-guard")
            .unwrap()
            .in_flight_chunks
            .is_empty()
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(
        inner
            .lock()
            .await
            .active
            .get("xfer-guard")
            .unwrap()
            .in_flight_chunks
            .is_empty(),
        "contended drop guard must release in_flight_chunks asynchronously"
    );
}
