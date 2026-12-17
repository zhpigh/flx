//! Real async UDP multipath endpoint & fault-injectable loopback bridge for zero-mock
//! `MultipathSession` failover verification (Wi-Fi/Direct primary + 5G/Relay hot-standby).

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::multipath::{
    FailoverEvent, MultipathError, MultipathFrame, MultipathFrameKind, MultipathReceiver,
    MultipathSession,
};
use crate::multipath_wire::DeliveredFrame;

/// Real loopback UDP path proxy with atomic blackhole fault-injection switch.
#[derive(Debug)]
pub struct FaultableUdpPath {
    pub entry_addr: SocketAddr,
    blackhole: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

impl FaultableUdpPath {
    /// Start a real UDP relay leg forwarding bidirectionally between sender and `peer_addr`.
    pub async fn start_loopback(peer_addr: SocketAddr) -> io::Result<Self> {
        let front = UdpSocket::bind("127.0.0.1:0").await?;
        let back = UdpSocket::bind("127.0.0.1:0").await?;
        let entry_addr = front.local_addr()?;
        let blackhole = Arc::new(AtomicBool::new(false));
        let bh = Arc::clone(&blackhole);

        let task = flx_core::spawn_boxed(async move {
            let mut client_addr: Option<SocketAddr> = None;
            let mut fbuf = [0u8; 4096];
            let mut bbuf = [0u8; 4096];
            loop {
                tokio::select! {
                    res = front.recv_from(&mut fbuf) => {
                        if let Ok((n, src)) = res {
                            client_addr = Some(src);
                            if !bh.load(Ordering::Acquire) {
                                let _ = back.send_to(&fbuf[..n], peer_addr).await;
                            }
                        } else {
                            break;
                        }
                    }
                    res = back.recv_from(&mut bbuf) => {
                        if let Ok((n, _)) = res {
                            if !bh.load(Ordering::Acquire) {
                                if let Some(dst) = client_addr {
                                    let _ = front.send_to(&bbuf[..n], dst).await;
                                }
                            }
                        } else {
                            break;
                        }
                    }
                }
            }
        });

        Ok(Self {
            entry_addr,
            blackhole,
            task,
        })
    }

    /// Inject or clear real packet blackhole on this UDP path.
    pub fn set_blackhole(&self, drop_all: bool) {
        self.blackhole.store(drop_all, Ordering::Release);
    }
}

impl Drop for FaultableUdpPath {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Real async UDP receiver endpoint wrapping `MultipathReceiver`.
#[derive(Debug)]
pub struct MultipathUdpPeer {
    pub listen_addr: SocketAddr,
    delivered: Arc<Mutex<Vec<DeliveredFrame>>>,
    receiver: Arc<Mutex<MultipathReceiver>>,
    task: JoinHandle<()>,
}

impl MultipathUdpPeer {
    pub async fn start_loopback(session_id: [u8; 16], auth_key: [u8; 32]) -> io::Result<Self> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        let listen_addr = sock.local_addr()?;
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let receiver = Arc::new(Mutex::new(MultipathReceiver::new(session_id)));
        let del_clone = Arc::clone(&delivered);
        let rx_clone = Arc::clone(&receiver);

        let task = flx_core::spawn_boxed(async move {
            let mut buf = [0u8; 4096];
            while let Ok((n, src)) = sock.recv_from(&mut buf).await {
                let Ok(frame) = MultipathFrame::decode_authenticated(&buf[..n], &auth_key) else {
                    continue;
                };
                if frame.kind != MultipathFrameKind::Data {
                    continue;
                }
                let mut rx = rx_clone.lock().await;
                if let Ok((ack, items)) = rx.ingest(frame) {
                    drop(rx);
                    if !items.is_empty() {
                        del_clone.lock().await.extend(items);
                    }
                    if let Ok(wire) = ack.encode_authenticated(&auth_key) {
                        let _ = sock.send_to(&wire, src).await;
                    }
                }
            }
        });

        Ok(Self {
            listen_addr,
            delivered,
            receiver,
            task,
        })
    }

    pub async fn delivered_snapshot(&self) -> Vec<DeliveredFrame> {
        self.delivered.lock().await.clone()
    }

    pub async fn duplicates_ignored(&self) -> u64 {
        self.receiver.lock().await.duplicates_ignored()
    }
}

impl Drop for MultipathUdpPeer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Send one payload over `sock` using `session`, awaiting ACK or seamlessly failing over
/// to hot-standby once primary exceeds `failover_timeout` (>150ms) with zero sequence gap.
pub async fn send_with_zero_drop_failover(
    sock: &UdpSocket,
    session: &mut MultipathSession,
    auth_key: &[u8; 32],
    payload: Vec<u8>,
    max_wait: Duration,
) -> Result<(u64, Option<FailoverEvent>), MultipathError> {
    let (addr, frame) = session.prepare_send(payload, Instant::now())?;
    let target_seq = frame.seq;
    let wire = frame.encode_authenticated(auth_key)?;
    sock.send_to(&wire, addr)
        .await
        .map_err(|e| MultipathError::MalformedFrame(e.to_string()))?;

    let deadline = Instant::now() + max_wait;
    let mut failover_seen = None;
    let mut buf = [0u8; 2048];

    while Instant::now() < deadline {
        if let Some((ev, new_addr, retransmits)) = session.evaluate_failover(Instant::now())? {
            failover_seen = Some(ev);
            for rf in retransmits {
                let rf_wire = rf.encode_authenticated(auth_key)?;
                sock.send_to(&rf_wire, new_addr)
                    .await
                    .map_err(|e| MultipathError::MalformedFrame(e.to_string()))?;
            }
        }
        match tokio::time::timeout(Duration::from_millis(15), sock.recv_from(&mut buf)).await {
            Ok(Ok((n, src_addr))) => {
                if let Ok(ack) = MultipathFrame::decode_authenticated(&buf[..n], auth_key)
                    && ack.kind == MultipathFrameKind::Ack
                    && ack.session_id == session.session_id()
                    && session.leg_remote_addr(ack.path_id) == Some(src_addr)
                {
                    let _ = session.on_ack(ack.path_id, ack.seq, Instant::now());
                    if ack.seq == target_seq && session.inflight_len() == 0 {
                        return Ok((target_seq, failover_seen));
                    }
                }
            }
            Ok(Err(e)) => return Err(MultipathError::MalformedFrame(e.to_string())),
            Err(_) => {}
        }
    }
    Err(MultipathError::NoHealthyPath)
}
