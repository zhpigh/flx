//! Public handle for `DoubleSymmetricSession`: 0s encrypted relay first-connect,
//! bounded predicted-port UDP punching, seamless `< 15ms` direct P2P promotion,
//! and hard-isolated same-circle Exit Node borrow fallback.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::circle::CircleRootKey;

use super::predictor::{PunchRole, SymmetricPortPredictor};
use super::session_driver::{SessionCmd, SessionDriver};
use super::session_types::{DoubleSymmetricConfig, DoubleSymmetricTelemetry, TraversalSendReceipt};
use super::transport::TraversalSocket;
use super::wire::{NatTraversalError, NatTraversalFrame, NatTraversalFrameKind};

/// Real async double-symmetric NAT traversal session handle.
#[derive(Debug)]
pub struct DoubleSymmetricSession {
    pub local_addr: SocketAddr,
    cmd_tx: mpsc::Sender<SessionCmd>,
    max_send_wait: Duration,
    task: JoinHandle<()>,
}

impl DoubleSymmetricSession {
    /// Start a new session on `sock`, immediately registering on `cfg.relay_addr` for 0s first-connect.
    pub async fn start(
        sock: TraversalSocket,
        circle_key: CircleRootKey,
        cfg: DoubleSymmetricConfig,
    ) -> io::Result<Self> {
        let local_addr = sock.local_addr()?;
        let reg = NatTraversalFrame {
            kind: NatTraversalFrameKind::RelayRegister,
            circle_tag: [0u8; 8],
            session_id: cfg.session_id,
            sender_tag: cfg.local_tag,
            target_tag: cfg.remote_tag,
            seq: 0,
            nonce: SessionDriver::random_nonce(),
            payload: Vec::new(),
        };
        if let Ok(wire) = reg.seal(&circle_key, &cfg.circle_id) {
            let _ = sock.send_to(&wire, cfg.relay_addr).await;
        }

        let mut seed_bytes = [0u8; 8];
        let _ = getrandom::fill(&mut seed_bytes);
        let role = PunchRole::from_peer_tags(cfg.local_tag, cfg.remote_tag);
        let predictor = cfg.remote_punch_target.map(|target| {
            SymmetricPortPredictor::new(
                target,
                role,
                cfg.punch_budget,
                u64::from_be_bytes(seed_bytes),
            )
        });

        let max_send_wait = cfg.max_send_wait;
        let (cmd_tx, cmd_rx) = mpsc::channel(256);
        let driver = SessionDriver::new(cfg, circle_key, sock, predictor);
        let task = flx_core::spawn_boxed(driver.run(cmd_rx));
        Ok(Self {
            local_addr,
            cmd_tx,
            max_send_wait,
            task,
        })
    }

    /// Send an AEAD-encrypted, strictly ordered control frame and await peer ACK.
    pub async fn send_control(
        &self,
        payload: Vec<u8>,
    ) -> Result<TraversalSendReceipt, NatTraversalError> {
        let (ack_tx, ack_rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCmd::SendControl { payload, ack_tx })
            .await
            .map_err(|_| NatTraversalError::Io("session closed".to_string()))?;
        timeout(self.max_send_wait, ack_rx)
            .await
            .map_err(|_| NatTraversalError::Timeout)?
            .map_err(|_| NatTraversalError::Io("ack channel dropped".to_string()))?
    }

    /// Fetch a consistent live telemetry snapshot from the background driver.
    pub async fn telemetry(&self) -> Result<DoubleSymmetricTelemetry, NatTraversalError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCmd::Telemetry(tx))
            .await
            .map_err(|_| NatTraversalError::Io("session closed".to_string()))?;
        rx.await
            .map_err(|_| NatTraversalError::Io("telemetry dropped".to_string()))
    }
}

impl Drop for DoubleSymmetricSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}
