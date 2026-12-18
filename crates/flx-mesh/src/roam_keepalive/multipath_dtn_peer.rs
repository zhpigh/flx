//! Real async loopback UDP responder peer ([`MultipathDtnPeer`]) for concurrent multi-path
//! probing and strictly ordered zero-drop DTN frame delivery.

use flx_core::{VecMap, VecSet};
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::net::UdpSocket;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::circle::CircleRootKey;

use super::dtn_queue::DtnPriority;
use super::multipath_dtn::{DtnWireFrame, DtnWireKind, MultipathDeliveredFrame};

const MAX_PEER_REORDER_BUF: usize = 512;

#[derive(Debug)]
struct PeerInner {
    circle_id: String,
    circle_key: CircleRootKey,
    session_id: [u8; 16],
    next_expected_ctrl_seq: u64,
    ctrl_reorder: VecMap<u64, MultipathDeliveredFrame>,
    delivered_ctrl: Vec<MultipathDeliveredFrame>,
    seen_non_ctrl: VecSet<(u8, u64)>,
    delivered_non_ctrl: Vec<MultipathDeliveredFrame>,
    probes_answered: u64,
}

impl PeerInner {
    fn handle(&mut self, raw: &[u8]) -> Option<Vec<u8>> {
        let frame = DtnWireFrame::decode_verified(raw, &self.circle_key, &self.circle_id).ok()?;
        if frame.session_id != self.session_id {
            return None;
        }
        match frame.kind {
            DtnWireKind::ProbePing => {
                self.probes_answered = self.probes_answered.saturating_add(1);
                DtnWireFrame {
                    kind: DtnWireKind::ProbePong,
                    path_id: frame.path_id,
                    priority: frame.priority,
                    session_id: self.session_id,
                    seq: frame.seq,
                    payload: frame.payload,
                }
                .encode_signed(&self.circle_key, &self.circle_id)
                .ok()
            }
            DtnWireKind::DtnData => {
                if frame.seq == 0 {
                    return None;
                }
                if frame.priority == DtnPriority::CriticalControl {
                    if !self.ingest_critical(frame.seq, frame.path_id, frame.payload) {
                        return None;
                    }
                } else {
                    let key = (frame.priority as u8, frame.seq);
                    if self.seen_non_ctrl.insert(key) {
                        if self.seen_non_ctrl.len() > 2048 {
                            self.seen_non_ctrl.pop_first();
                        }
                        self.delivered_non_ctrl.push(MultipathDeliveredFrame {
                            seq: frame.seq,
                            priority: frame.priority,
                            received_on_path_id: frame.path_id,
                            payload: frame.payload,
                        });
                    }
                }
                DtnWireFrame {
                    kind: DtnWireKind::DtnAck,
                    path_id: frame.path_id,
                    priority: frame.priority,
                    session_id: self.session_id,
                    seq: frame.seq,
                    payload: Vec::new(),
                }
                .encode_signed(&self.circle_key, &self.circle_id)
                .ok()
            }
            _ => None,
        }
    }

    fn ingest_critical(&mut self, seq: u64, path_id: u8, payload: Vec<u8>) -> bool {
        if seq < self.next_expected_ctrl_seq || self.ctrl_reorder.contains_key(&seq) {
            return true;
        }
        let item = MultipathDeliveredFrame {
            seq,
            priority: DtnPriority::CriticalControl,
            received_on_path_id: path_id,
            payload,
        };
        if seq == self.next_expected_ctrl_seq {
            self.delivered_ctrl.push(item);
            self.next_expected_ctrl_seq = self.next_expected_ctrl_seq.saturating_add(1);
            while let Some(next) = self.ctrl_reorder.remove(&self.next_expected_ctrl_seq) {
                self.delivered_ctrl.push(next);
                self.next_expected_ctrl_seq = self.next_expected_ctrl_seq.saturating_add(1);
            }
            return true;
        }
        if self.ctrl_reorder.len() >= MAX_PEER_REORDER_BUF {
            return false;
        }
        self.ctrl_reorder.insert(seq, item);
        true
    }
}

/// Real async loopback UDP receiver for [`super::MultipathDtnSession`].
#[derive(Debug)]
pub struct MultipathDtnPeer {
    pub listen_addr: SocketAddr,
    inner: Arc<Mutex<PeerInner>>,
    task: JoinHandle<()>,
}

impl MultipathDtnPeer {
    pub async fn start_loopback(
        circle_id: impl Into<String>,
        circle_key: CircleRootKey,
        session_id: [u8; 16],
    ) -> io::Result<Self> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        let listen_addr = sock.local_addr()?;
        let inner = Arc::new(Mutex::new(PeerInner {
            circle_id: circle_id.into(),
            circle_key,
            session_id,
            next_expected_ctrl_seq: 1,
            ctrl_reorder: VecMap::new(),
            delivered_ctrl: Vec::new(),
            seen_non_ctrl: VecSet::new(),
            delivered_non_ctrl: Vec::new(),
            probes_answered: 0,
        }));
        let st = Arc::clone(&inner);
        let task = flx_core::spawn_boxed(async move {
            let mut buf = [0u8; 2048];
            while let Ok((n, src)) = sock.recv_from(&mut buf).await {
                if let Some(reply) = st.lock().await.handle(&buf[..n]) {
                    let _ = sock.send_to(&reply, src).await;
                }
            }
        });
        Ok(Self {
            listen_addr,
            inner,
            task,
        })
    }

    pub async fn delivered_critical_frames(&self) -> Vec<MultipathDeliveredFrame> {
        self.inner.lock().await.delivered_ctrl.clone()
    }

    pub async fn delivered_non_critical_frames(&self) -> Vec<MultipathDeliveredFrame> {
        self.inner.lock().await.delivered_non_ctrl.clone()
    }

    pub async fn probes_answered(&self) -> u64 {
        self.inner.lock().await.probes_answered
    }
}

impl Drop for MultipathDtnPeer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
