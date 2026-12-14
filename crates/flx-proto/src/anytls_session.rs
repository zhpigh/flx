//! Live multiplexed AnyTLS v2 session managing one outer TLS connection across many logical streams.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::outbound::BoxedStream;
use flx_core::{OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

use crate::addr::encode_socks5_addr;
use crate::anytls::AnyTlsConfig;
use crate::anytls_wire::{
    AnyTlsCommand, AnyTlsFrame, AnyTlsPaddingScheme, encode_anytls_handshake, parse_settings_map,
};

const ANYTLS_WRITE_CHUNK: usize = 16_384;
const ANYTLS_STREAM_CHAN_CAP: usize = 64;
const ANYTLS_SESSION_TX_CAP: usize = 256;
const ANYTLS_SYNACK_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct StreamSlot {
    data_tx: mpsc::Sender<Vec<u8>>,
    syn_ack_tx: Option<oneshot::Sender<Result<(), String>>>,
}

/// Live multiplexed AnyTLS session sharing one outer TLS connection across many logical streams.
#[derive(Debug)]
pub struct AnyTlsSession {
    cmd_tx: mpsc::Sender<AnyTlsFrame>,
    streams: Arc<StdMutex<HashMap<u32, StreamSlot>>>,
    next_stream_id: AtomicU32,
    alive: Arc<AtomicBool>,
    last_activity_ms: Arc<AtomicU64>,
    active_streams: Arc<AtomicUsize>,
    server_version: Arc<AtomicU8>,
    padding: Arc<StdMutex<AnyTlsPaddingScheme>>,
    packet_counter: AtomicUsize,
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
        let streams: Arc<StdMutex<HashMap<u32, StreamSlot>>> =
            Arc::new(StdMutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let last_activity_ms = Arc::new(AtomicU64::new(unix_now_ms()));
        let active_streams = Arc::new(AtomicUsize::new(0));
        let server_version = Arc::new(AtomicU8::new(2));
        let padding = Arc::new(StdMutex::new(cfg.padding.clone()));

        spawn_writer_loop(
            writer,
            cmd_rx,
            Arc::clone(&alive),
            Arc::clone(&last_activity_ms),
        );
        spawn_reader_loop(
            reader,
            cmd_tx.clone(),
            Arc::clone(&streams),
            Arc::clone(&alive),
            Arc::clone(&last_activity_ms),
            Arc::clone(&server_version),
            Arc::clone(&padding),
        );

        Ok(Arc::new(Self {
            cmd_tx,
            streams,
            next_stream_id: AtomicU32::new(1),
            alive,
            last_activity_ms,
            active_streams,
            server_version,
            padding,
            packet_counter: AtomicUsize::new(2),
        }))
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire) && !self.cmd_tx.is_closed()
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

    /// Open a logical multiplexed stream to `target` (`cmdSYN` + SOCKS5 addr `cmdPSH` + `cmdSYNACK`).
    pub async fn open_stream(
        self: &Arc<Self>,
        target: &TargetAddr,
    ) -> Result<BoxedStream, OutboundError> {
        if !self.is_alive() {
            return Err(OutboundError::HandshakeFailed(
                "anytls session not alive".into(),
            ));
        }
        let sid = self.next_stream_id.fetch_add(1, Ordering::Relaxed);
        let mut addr_buf = Vec::with_capacity(64);
        encode_socks5_addr(target, &mut addr_buf)?;

        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>(ANYTLS_STREAM_CHAN_CAP);
        let (ack_tx, ack_rx) = oneshot::channel::<Result<(), String>>();
        {
            let mut guard = self
                .streams
                .lock()
                .map_err(|_| OutboundError::HandshakeFailed("streams mutex poisoned".into()))?;
            guard.insert(
                sid,
                StreamSlot {
                    data_tx: in_tx,
                    syn_ack_tx: Some(ack_tx),
                },
            );
        }

        if self.cmd_tx.send(AnyTlsFrame::syn(sid)).await.is_err()
            || self
                .cmd_tx
                .send(AnyTlsFrame::psh(sid, addr_buf))
                .await
                .is_err()
        {
            self.remove_stream(sid);
            return Err(OutboundError::HandshakeFailed(
                "failed sending AnyTLS SYN".into(),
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

        if self.server_version.load(Ordering::Acquire) >= 2 {
            match tokio::time::timeout(ANYTLS_SYNACK_TIMEOUT, ack_rx).await {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(msg))) => {
                    self.remove_stream(sid);
                    return Err(OutboundError::HandshakeFailed(msg));
                }
                Ok(Err(_)) => {
                    self.remove_stream(sid);
                    return Err(OutboundError::HandshakeFailed(
                        "anytls session closed before SYNACK".into(),
                    ));
                }
                Err(_) => {
                    self.remove_stream(sid);
                    return Err(OutboundError::HandshakeFailed(
                        "anytls SYNACK timeout".into(),
                    ));
                }
            }
        }

        let (client_end, bridge_end) = tokio::io::duplex(65_536);
        self.active_streams.fetch_add(1, Ordering::AcqRel);
        spawn_stream_bridge(Arc::clone(self), sid, bridge_end, in_rx);
        Ok(Box::new(client_end) as BoxedStream)
    }

    fn remove_stream(&self, sid: u32) {
        if let Ok(mut guard) = self.streams.lock() {
            guard.remove(&sid);
        }
    }
}

fn spawn_writer_loop(
    mut writer: tokio::io::WriteHalf<BoxedStream>,
    mut cmd_rx: mpsc::Receiver<AnyTlsFrame>,
    alive: Arc<AtomicBool>,
    last_activity_ms: Arc<AtomicU64>,
) {
    tokio::spawn(async move {
        while let Some(frame) = cmd_rx.recv().await {
            if frame.write_to(&mut writer).await.is_err() {
                break;
            }
            while let Ok(more) = cmd_rx.try_recv() {
                if more.write_to(&mut writer).await.is_err() {
                    alive.store(false, Ordering::Release);
                    return;
                }
            }
            if writer.flush().await.is_err() {
                break;
            }
            last_activity_ms.store(unix_now_ms(), Ordering::Relaxed);
        }
        alive.store(false, Ordering::Release);
        let _ = writer.shutdown().await;
    });
}

fn spawn_reader_loop(
    mut reader: tokio::io::ReadHalf<BoxedStream>,
    cmd_tx: mpsc::Sender<AnyTlsFrame>,
    streams: Arc<StdMutex<HashMap<u32, StreamSlot>>>,
    alive: Arc<AtomicBool>,
    last_activity_ms: Arc<AtomicU64>,
    server_version: Arc<AtomicU8>,
    padding: Arc<StdMutex<AnyTlsPaddingScheme>>,
) {
    tokio::spawn(async move {
        let mut close_err = "anytls session closed by peer".to_string();
        while let Ok(frame) = AnyTlsFrame::read_from(&mut reader).await {
            last_activity_ms.store(unix_now_ms(), Ordering::Relaxed);
            match frame.cmd {
                AnyTlsCommand::Waste | AnyTlsCommand::HeartResponse => {}
                AnyTlsCommand::HeartRequest => {
                    let _ = cmd_tx.try_send(AnyTlsFrame::heart_response());
                }
                AnyTlsCommand::ServerSettings => {
                    let map = parse_settings_map(&frame.data);
                    if let Some(v) = map.get("v").and_then(|s| s.parse::<u8>().ok()) {
                        server_version.store(v, Ordering::Release);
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
                        && tx.send(frame.data).await.is_err()
                        && let Ok(mut guard) = streams.lock()
                    {
                        guard.remove(&frame.stream_id);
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
            for (_, mut slot) in guard.drain() {
                if let Some(ack) = slot.syn_ack_tx.take() {
                    let _ = ack.send(Err(close_err.clone()));
                }
            }
        }
    });
}

fn spawn_stream_bridge(
    session: Arc<AnyTlsSession>,
    sid: u32,
    bridge_end: tokio::io::DuplexStream,
    mut in_rx: mpsc::Receiver<Vec<u8>>,
) {
    let cmd_tx = session.cmd_tx.clone();
    tokio::spawn(async move {
        let (mut bridge_r, mut bridge_w) = tokio::io::split(bridge_end);
        let mut buf = vec![0u8; ANYTLS_WRITE_CHUNK];
        let mut rx_open = true;
        let mut tx_open = true;
        while rx_open || tx_open {
            tokio::select! {
                maybe_chunk = in_rx.recv(), if rx_open => {
                    match maybe_chunk {
                        Some(chunk) => {
                            if bridge_w.write_all(&chunk).await.is_err() {
                                break;
                            }
                        }
                        None => {
                            rx_open = false;
                            let _ = bridge_w.shutdown().await;
                        }
                    }
                }
                read_res = bridge_r.read(&mut buf), if tx_open => {
                    match read_res {
                        Ok(0) | Err(_) => {
                            tx_open = false;
                            let _ = cmd_tx.send(AnyTlsFrame::fin(sid)).await;
                        }
                        Ok(n) => {
                            if cmd_tx.send(AnyTlsFrame::psh(sid, buf[..n].to_vec())).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        }
        if tx_open {
            let _ = cmd_tx.send(AnyTlsFrame::fin(sid)).await;
        }
        session.remove_stream(sid);
        session.active_streams.fetch_sub(1, Ordering::AcqRel);
    });
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
