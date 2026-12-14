//! Live multiplexed AnyTLS v2 session with deterministic shutdown (`Drop` + `watch` + `WeakSender`),
//! decoupled full-duplex stream bridges, and cancellation-safe `open_stream` (P1-4 / P2-5).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use flx_core::outbound::BoxedStream;
use flx_core::{OutboundError, TargetAddr, Transport};
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot, watch};

use crate::addr::encode_socks5_addr;
use crate::anytls::AnyTlsConfig;
use crate::anytls_mux::{
    StreamSlot, spawn_reader_loop, spawn_stream_bridge, spawn_writer_loop, unix_now_ms,
};
use crate::anytls_wire::{AnyTlsFrame, AnyTlsPaddingScheme, encode_anytls_handshake};

const ANYTLS_STREAM_CHAN_CAP: usize = 64;
const ANYTLS_SESSION_TX_CAP: usize = 256;
const ANYTLS_SYNACK_TIMEOUT: Duration = Duration::from_secs(10);
/// Grace window on a brand-new session to hear `cmdServerSettings` / `cmdSYNACK` from a v2 server
/// before falling back cleanly to v1 streaming mode (so v1 servers never stall for 10s).
const ANYTLS_V1_DETECT_GRACE: Duration = Duration::from_millis(350);

/// Distinguishes target-side `cmdSYNACK` rejection (session remains healthy, P2-5)
/// from session/transport failure (evict from pool and redial).
#[derive(Debug)]
pub(crate) enum AnyTlsOpenError {
    TargetRejected(String),
    SessionBroken(OutboundError),
}

impl AnyTlsOpenError {
    pub(crate) fn into_outbound_error(self) -> OutboundError {
        match self {
            Self::TargetRejected(msg) => OutboundError::HandshakeFailed(msg),
            Self::SessionBroken(err) => err,
        }
    }
}

struct PendingStreamGuard<'a> {
    session: &'a AnyTlsSession,
    sid: u32,
    armed: bool,
}

impl Drop for PendingStreamGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.session.remove_stream(self.sid);
            let _ = self.session.cmd_tx.try_send(AnyTlsFrame::fin(self.sid));
        }
    }
}

/// Live multiplexed AnyTLS session sharing one outer TLS connection across many logical streams.
#[derive(Debug)]
pub struct AnyTlsSession {
    cmd_tx: mpsc::Sender<AnyTlsFrame>,
    shutdown_tx: watch::Sender<bool>,
    streams: Arc<StdMutex<HashMap<u32, StreamSlot>>>,
    next_stream_id: AtomicU32,
    alive: Arc<AtomicBool>,
    last_activity_ms: Arc<AtomicU64>,
    active_streams: Arc<AtomicUsize>,
    bg_tasks: Arc<AtomicUsize>,
    server_version_tx: watch::Sender<u8>,
    padding: Arc<StdMutex<AnyTlsPaddingScheme>>,
    packet_counter: AtomicUsize,
}

impl Drop for AnyTlsSession {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        let _ = self.shutdown_tx.send(true);
    }
}

impl AnyTlsSession {
    /// Dial a new outer TLS connection and perform the AnyTLS v2 handshake + `cmdSettings`.
    pub async fn connect(
        transport: &dyn Transport,
        cfg: &AnyTlsConfig,
    ) -> Result<Arc<Self>, OutboundError> {
        let mut tls_stream = transport.dial(&cfg.server).await?;
        let pad0 = cfg.padding.padding_for_packet(0)?;
        let mut init_buf = encode_anytls_handshake(&cfg.password, pad0)?;

        let pad_md5 = cfg.padding.md5_hex();
        let settings_frame =
            AnyTlsFrame::settings(&[("v", "2"), ("client", "flx/0.1"), ("padding-md5", &pad_md5)]);
        init_buf.extend_from_slice(&settings_frame.encode()?);

        let waste_len = cfg.padding.padding_for_packet(1)?;
        if waste_len > 0 {
            let waste_frame = AnyTlsFrame::waste(waste_len)?;
            init_buf.extend_from_slice(&waste_frame.encode()?);
        }

        tls_stream.write_all(&init_buf).await?;
        tls_stream.flush().await?;

        let (reader, writer) = tokio::io::split(tls_stream);
        let (cmd_tx, cmd_rx) = mpsc::channel::<AnyTlsFrame>(ANYTLS_SESSION_TX_CAP);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let streams: Arc<StdMutex<HashMap<u32, StreamSlot>>> =
            Arc::new(StdMutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let last_activity_ms = Arc::new(AtomicU64::new(unix_now_ms()));
        let active_streams = Arc::new(AtomicUsize::new(0));
        let bg_tasks = Arc::new(AtomicUsize::new(0));
        // 0 = negotiating (auto-detects v1 vs v2 from `cmdServerSettings` / `cmdSYNACK`).
        let (server_version_tx, _server_version_rx) = watch::channel(0u8);
        let padding = Arc::new(StdMutex::new(cfg.padding.clone()));

        spawn_writer_loop(
            writer,
            cmd_rx,
            shutdown_tx.clone(),
            shutdown_rx.clone(),
            Arc::clone(&alive),
            Arc::clone(&last_activity_ms),
            Arc::clone(&bg_tasks),
        );
        spawn_reader_loop(
            reader,
            cmd_tx.downgrade(),
            shutdown_tx.clone(),
            shutdown_rx,
            Arc::clone(&streams),
            Arc::clone(&alive),
            Arc::clone(&last_activity_ms),
            server_version_tx.clone(),
            Arc::clone(&padding),
            Arc::clone(&bg_tasks),
        );

        Ok(Arc::new(Self {
            cmd_tx,
            shutdown_tx,
            streams,
            next_stream_id: AtomicU32::new(1),
            alive,
            last_activity_ms,
            active_streams,
            bg_tasks,
            server_version_tx,
            padding,
            packet_counter: AtomicUsize::new(2),
        }))
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire) && !self.cmd_tx.is_closed()
    }

    pub fn background_task_count(&self) -> usize {
        self.bg_tasks.load(Ordering::Acquire)
    }

    pub fn background_task_counter(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.bg_tasks)
    }

    pub fn is_idle_expired(&self, timeout: Duration) -> bool {
        if self.active_streams.load(Ordering::Acquire) > 0 {
            return false;
        }
        let elapsed = unix_now_ms().saturating_sub(self.last_activity_ms.load(Ordering::Relaxed));
        elapsed >= timeout.as_millis() as u64
    }

    pub async fn send_heartbeat(&self) -> Result<(), OutboundError> {
        self.cmd_tx
            .send(AnyTlsFrame::heart_request())
            .await
            .map_err(|_| OutboundError::HandshakeFailed("anytls session closed".into()))
    }

    /// Open a logical multiplexed stream to `target`.
    pub async fn open_stream(
        self: &Arc<Self>,
        target: &TargetAddr,
    ) -> Result<BoxedStream, OutboundError> {
        self.open_stream_checked(target)
            .await
            .map_err(AnyTlsOpenError::into_outbound_error)
    }

    pub(crate) async fn open_stream_checked(
        self: &Arc<Self>,
        target: &TargetAddr,
    ) -> Result<BoxedStream, AnyTlsOpenError> {
        if !self.is_alive() {
            return Err(AnyTlsOpenError::SessionBroken(
                OutboundError::HandshakeFailed("anytls session not alive".into()),
            ));
        }
        let sid = self.next_stream_id.fetch_add(1, Ordering::Relaxed);
        let mut addr_buf = Vec::with_capacity(64);
        encode_socks5_addr(target, &mut addr_buf)
            .map_err(|e| AnyTlsOpenError::SessionBroken(OutboundError::Io(e)))?;

        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>(ANYTLS_STREAM_CHAN_CAP);
        let (ack_tx, ack_rx) = oneshot::channel::<Result<(), String>>();
        {
            let mut guard = self.streams.lock().map_err(|_| {
                AnyTlsOpenError::SessionBroken(OutboundError::HandshakeFailed(
                    "streams mutex poisoned".into(),
                ))
            })?;
            guard.insert(
                sid,
                StreamSlot {
                    data_tx: in_tx,
                    syn_ack_tx: Some(ack_tx),
                },
            );
        }
        let mut cleanup = PendingStreamGuard {
            session: self,
            sid,
            armed: true,
        };

        if self.cmd_tx.send(AnyTlsFrame::syn(sid)).await.is_err()
            || self
                .cmd_tx
                .send(AnyTlsFrame::psh(sid, addr_buf))
                .await
                .is_err()
        {
            return Err(AnyTlsOpenError::SessionBroken(
                OutboundError::HandshakeFailed("failed sending AnyTLS SYN".into()),
            ));
        }

        let pkt_idx = self.packet_counter.fetch_add(1, Ordering::Relaxed);
        let pad_len = self
            .padding
            .lock()
            .ok()
            .and_then(|p| p.padding_for_packet(pkt_idx).ok())
            .unwrap_or(0);
        if pad_len > 0
            && let Ok(waste) = AnyTlsFrame::waste(pad_len)
        {
            let _ = self.cmd_tx.try_send(waste);
        }

        self.wait_for_syn_ack(sid, ack_rx, &mut cleanup).await?;

        cleanup.armed = false;
        let (client_end, bridge_end) = tokio::io::duplex(65_536);
        self.active_streams.fetch_add(1, Ordering::AcqRel);
        spawn_stream_bridge(
            Arc::clone(self),
            sid,
            bridge_end,
            in_rx,
            self.cmd_tx.clone(),
            self.shutdown_tx.subscribe(),
            self.shutdown_tx.subscribe(),
        );
        Ok(Box::new(client_end) as BoxedStream)
    }

    async fn wait_for_syn_ack(
        &self,
        sid: u32,
        mut ack_rx: oneshot::Receiver<Result<(), String>>,
        cleanup: &mut PendingStreamGuard<'_>,
    ) -> Result<(), AnyTlsOpenError> {
        let mut ver = *self.server_version_tx.borrow();
        if ver == 1 {
            self.clear_syn_ack_slot(sid);
            return Ok(());
        }
        if ver == 0 {
            let mut ver_rx = self.server_version_tx.subscribe();
            let mut shutdown_rx = self.shutdown_tx.subscribe();
            let grace = tokio::time::sleep(ANYTLS_V1_DETECT_GRACE);
            tokio::pin!(grace);
            loop {
                tokio::select! {
                    biased;
                    ack = &mut ack_rx => return self.resolve_syn_ack(sid, ack, cleanup),
                    changed = ver_rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        ver = *ver_rx.borrow();
                        if ver == 1 {
                            self.clear_syn_ack_slot(sid);
                            return Ok(());
                        }
                        if ver >= 2 {
                            break;
                        }
                    }
                    _ = shutdown_rx.changed() => {
                        return Err(AnyTlsOpenError::SessionBroken(
                            OutboundError::HandshakeFailed("anytls session closed before SYNACK".into()),
                        ));
                    }
                    _ = &mut grace => {
                        if !self.is_alive() {
                            return Err(AnyTlsOpenError::SessionBroken(
                                OutboundError::HandshakeFailed("anytls session closed during negotiation".into()),
                            ));
                        }
                        if *self.server_version_tx.borrow() == 0 {
                            let _ = self.server_version_tx.send(1);
                        }
                        self.clear_syn_ack_slot(sid);
                        return Ok(());
                    }
                }
            }
        }
        match tokio::time::timeout(ANYTLS_SYNACK_TIMEOUT, ack_rx).await {
            Ok(ack) => self.resolve_syn_ack(sid, ack, cleanup),
            Err(_) => Err(AnyTlsOpenError::SessionBroken(
                OutboundError::HandshakeFailed("anytls SYNACK timeout".into()),
            )),
        }
    }

    fn resolve_syn_ack(
        &self,
        sid: u32,
        ack: Result<Result<(), String>, oneshot::error::RecvError>,
        cleanup: &mut PendingStreamGuard<'_>,
    ) -> Result<(), AnyTlsOpenError> {
        match ack {
            Ok(Ok(())) => Ok(()),
            Ok(Err(msg)) => {
                cleanup.armed = false;
                self.remove_stream(sid);
                // If peer closed the pooled session (e.g. idle timeout or Alert), classify as
                // SessionBroken so `connect_pooled` evicts and redials immediately on first use.
                if !self.is_alive() {
                    return Err(AnyTlsOpenError::SessionBroken(
                        OutboundError::HandshakeFailed(msg),
                    ));
                }
                Err(AnyTlsOpenError::TargetRejected(msg))
            }
            Err(_) => Err(AnyTlsOpenError::SessionBroken(
                OutboundError::HandshakeFailed("anytls session closed before SYNACK".into()),
            )),
        }
    }

    fn clear_syn_ack_slot(&self, sid: u32) {
        if let Ok(mut guard) = self.streams.lock()
            && let Some(slot) = guard.get_mut(&sid)
        {
            slot.syn_ack_tx = None;
        }
    }

    pub(crate) fn finish_stream(&self, sid: u32) {
        self.remove_stream(sid);
        self.active_streams.fetch_sub(1, Ordering::AcqRel);
    }

    fn remove_stream(&self, sid: u32) {
        if let Ok(mut guard) = self.streams.lock() {
            guard.remove(&sid);
        }
    }
}
