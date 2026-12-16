//! Background reader/writer loops and decoupled full-duplex stream bridges for `AnyTlsSession` (P1-4).

use flx_core::vec_map::VecMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::outbound::BoxedStream;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};

use crate::anytls_session::AnyTlsSession;
use crate::anytls_wire::{AnyTlsCommand, AnyTlsFrame, AnyTlsPaddingScheme, parse_settings_map};

const ANYTLS_WRITE_CHUNK: usize = 16_384;
const ANYTLS_SLOW_STREAM_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Debug)]
pub(crate) struct StreamSlot {
    pub data_tx: mpsc::Sender<Vec<u8>>,
    pub syn_ack_tx: Option<oneshot::Sender<Result<(), String>>>,
}

struct TaskCounterGuard(Arc<AtomicUsize>);
impl Drop for TaskCounterGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct StreamActivityGuard {
    session: Arc<AnyTlsSession>,
    sid: u32,
}

impl Drop for StreamActivityGuard {
    fn drop(&mut self) {
        self.session.finish_stream(self.sid);
    }
}

pub(crate) fn spawn_writer_loop(
    mut writer: tokio::io::WriteHalf<BoxedStream>,
    mut cmd_rx: mpsc::Receiver<AnyTlsFrame>,
    shutdown_tx: watch::Sender<bool>,
    mut shutdown_rx: watch::Receiver<bool>,
    alive: Arc<AtomicBool>,
    last_activity_ms: Arc<AtomicU64>,
    bg_tasks: Arc<AtomicUsize>,
) {
    bg_tasks.fetch_add(1, Ordering::AcqRel);
    flx_core::spawn_boxed(async move {
        let _guard = TaskCounterGuard(bg_tasks);
        loop {
            let frame = tokio::select! {
                biased;
                _ = shutdown_rx.changed() => break,
                maybe = cmd_rx.recv() => match maybe {
                    Some(f) => f,
                    None => break,
                }
            };
            if frame.write_to(&mut writer).await.is_err() {
                break;
            }
            while let Ok(more) = cmd_rx.try_recv() {
                if more.write_to(&mut writer).await.is_err() {
                    alive.store(false, Ordering::Release);
                    let _ = shutdown_tx.send(true);
                    let _ = writer.shutdown().await;
                    return;
                }
            }
            if writer.flush().await.is_err() {
                break;
            }
            last_activity_ms.store(unix_now_ms(), Ordering::Relaxed);
        }
        alive.store(false, Ordering::Release);
        let _ = shutdown_tx.send(true);
        let _ = writer.shutdown().await;
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_reader_loop(
    mut reader: tokio::io::ReadHalf<BoxedStream>,
    cmd_tx: mpsc::WeakSender<AnyTlsFrame>,
    shutdown_tx: watch::Sender<bool>,
    mut shutdown_rx: watch::Receiver<bool>,
    streams: Arc<StdMutex<VecMap<u32, StreamSlot>>>,
    alive: Arc<AtomicBool>,
    last_activity_ms: Arc<AtomicU64>,
    server_version_tx: watch::Sender<u8>,
    padding: Arc<StdMutex<AnyTlsPaddingScheme>>,
    bg_tasks: Arc<AtomicUsize>,
) {
    bg_tasks.fetch_add(1, Ordering::AcqRel);
    flx_core::spawn_boxed(async move {
        let _guard = TaskCounterGuard(bg_tasks);
        let mut close_err = "anytls session closed by peer".to_string();
        loop {
            let frame = tokio::select! {
                biased;
                _ = shutdown_rx.changed() => break,
                res = AnyTlsFrame::read_from(&mut reader) => match res {
                    Ok(f) => f,
                    Err(_) => break,
                }
            };
            last_activity_ms.store(unix_now_ms(), Ordering::Relaxed);
            match frame.cmd {
                AnyTlsCommand::Waste | AnyTlsCommand::HeartResponse => {}
                AnyTlsCommand::HeartRequest => {
                    if let Some(tx) = cmd_tx.upgrade() {
                        let _ = tx.try_send(AnyTlsFrame::heart_response());
                    }
                }
                AnyTlsCommand::ServerSettings => {
                    let map = parse_settings_map(&frame.data);
                    if let Some(v) = map.get("v").and_then(|s| s.parse::<u8>().ok()) {
                        let _ = server_version_tx.send(v);
                    }
                }
                AnyTlsCommand::UpdatePaddingScheme => {
                    if let Ok(mut p) = padding.lock() {
                        p.apply_raw_scheme(&String::from_utf8_lossy(&frame.data));
                    }
                }
                AnyTlsCommand::Alert => {
                    let msg = String::from_utf8_lossy(&frame.data).trim().to_string();
                    if !msg.is_empty() {
                        close_err = format!("anytls alert: {msg}");
                    }
                    break;
                }
                AnyTlsCommand::SynAck => {
                    if *server_version_tx.borrow() == 0 {
                        let _ = server_version_tx.send(2);
                    }
                    let res = if frame.data.is_empty() {
                        Ok(())
                    } else {
                        Err(String::from_utf8_lossy(&frame.data).into_owned())
                    };
                    if let Ok(mut guard) = streams.lock() {
                        if let Some(slot) = guard.get_mut(&frame.stream_id)
                            && let Some(ack) = slot.syn_ack_tx.take()
                        {
                            let _ = ack.send(res.clone());
                        }
                        if res.is_err() {
                            guard.remove(&frame.stream_id);
                        }
                    }
                }
                AnyTlsCommand::Psh => {
                    let tx_opt = streams.lock().ok().and_then(|mut guard| {
                        let slot = guard.get_mut(&frame.stream_id)?;
                        if let Some(ack) = slot.syn_ack_tx.take() {
                            let _ = ack.send(Ok(()));
                        }
                        Some(slot.data_tx.clone())
                    });
                    if let Some(tx) = tx_opt
                        && !frame.data.is_empty()
                    {
                        let ok = match tx.try_send(frame.data) {
                            Ok(()) => true,
                            Err(mpsc::error::TrySendError::Full(data)) => {
                                tokio::select! {
                                    biased;
                                    _ = shutdown_rx.changed() => false,
                                    res = tokio::time::timeout(ANYTLS_SLOW_STREAM_TIMEOUT, tx.send(data)) => {
                                        matches!(res, Ok(Ok(())))
                                    }
                                }
                            }
                            Err(mpsc::error::TrySendError::Closed(_)) => false,
                        };
                        if !ok {
                            if let Ok(mut guard) = streams.lock() {
                                guard.remove(&frame.stream_id);
                            }
                            if let Some(strong) = cmd_tx.upgrade() {
                                let _ = strong.try_send(AnyTlsFrame::fin(frame.stream_id));
                            }
                        }
                    }
                }
                AnyTlsCommand::Fin => {
                    if let Ok(mut guard) = streams.lock()
                        && let Some(mut slot) = guard.remove(&frame.stream_id)
                        && let Some(ack) = slot.syn_ack_tx.take()
                    {
                        let _ = ack.send(Err("anytls stream closed with FIN".to_string()));
                    }
                }
                AnyTlsCommand::Syn | AnyTlsCommand::Settings => {}
            }
        }
        alive.store(false, Ordering::Release);
        if let Ok(mut guard) = streams.lock() {
            for (_, mut slot) in std::mem::take(&mut *guard) {
                if let Some(ack) = slot.syn_ack_tx.take() {
                    let _ = ack.send(Err(close_err.clone()));
                }
            }
        }
        let _ = shutdown_tx.send(true);
    });
}

/// Decoupled full-duplex stream bridge (separate read & write tasks prevent mux HoL deadlock, P1-4).
pub(crate) fn spawn_stream_bridge(
    session: Arc<AnyTlsSession>,
    sid: u32,
    bridge_end: tokio::io::DuplexStream,
    mut in_rx: mpsc::Receiver<Vec<u8>>,
    cmd_tx: mpsc::Sender<AnyTlsFrame>,
    mut stop_down: watch::Receiver<bool>,
    mut stop_up: watch::Receiver<bool>,
) {
    let (mut bridge_r, mut bridge_w) = tokio::io::split(bridge_end);
    let activity = Arc::new(StreamActivityGuard { session, sid });

    let act_down = Arc::clone(&activity);
    flx_core::spawn_boxed(async move {
        let _keep = act_down;
        loop {
            let chunk = tokio::select! {
                biased;
                _ = stop_down.changed() => break,
                item = in_rx.recv() => match item {
                    Some(c) => c,
                    None => break,
                }
            };
            if bridge_w.write_all(&chunk).await.is_err() {
                break;
            }
        }
        let _ = bridge_w.shutdown().await;
    });

    flx_core::spawn_boxed(async move {
        let _keep = activity;
        let mut buf = vec![0u8; ANYTLS_WRITE_CHUNK];
        loop {
            let n = tokio::select! {
                biased;
                _ = stop_up.changed() => break,
                res = bridge_r.read(&mut buf) => match res {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                }
            };
            if cmd_tx
                .send(AnyTlsFrame::psh(sid, buf[..n].to_vec()))
                .await
                .is_err()
            {
                break;
            }
        }
        let _ = cmd_tx.try_send(AnyTlsFrame::fin(sid));
    });
}

pub(crate) fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
