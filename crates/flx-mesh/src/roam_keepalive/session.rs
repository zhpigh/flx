//! Public async handle (`RoamKeepaliveSession`) for `< 300ms` Wi-Fi <-> 5G roaming keepalive,
//! NAT UDP port/endpoint rebinding, relay-backed zero-drop buffering, and automatic direct upgrade.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::circle::CircleRootKey;
use crate::path_probe::{PathSwitchEngine, PathTier};

use super::driver::{DriverCmd, DriverInit, RoamDriver};
use super::types::{RoamControlReceipt, RoamError, RoamKeepaliveConfig, RoamKeepaliveTelemetry};

/// Real async UDP roaming session with circle-authenticated endpoint migration (`< 300ms`),
/// zero-drop reliable control buffering, millisecond relay fallback, and NAT punch direct upgrade.
#[derive(Debug)]
pub struct RoamKeepaliveSession {
    cmd_tx: mpsc::Sender<DriverCmd>,
    max_send_wait: Duration,
    rebind_timeout: Duration,
    task: JoinHandle<()>,
}

impl RoamKeepaliveSession {
    /// Start a real loopback UDP roaming session bound to `circle_id` and `circle_key`.
    /// Completes the initial authenticated relay binding before returning so frames flow at `0s`.
    pub async fn start_loopback(
        circle_id: impl Into<String>,
        circle_key: CircleRootKey,
        session_id: [u8; 16],
        relay_addr: SocketAddr,
        direct_addr: SocketAddr,
        mut cfg: RoamKeepaliveConfig,
    ) -> Result<Self, RoamError> {
        if cfg.direct_tier == PathTier::RelayFallback {
            cfg.direct_tier = PathTier::LanDirect;
        }
        let sock = UdpSocket::bind("127.0.0.1:0")
            .await
            .map_err(|e| RoamError::Io(e.to_string()))?;
        let local_addr = sock
            .local_addr()
            .map_err(|e| RoamError::Io(e.to_string()))?;

        let mut engine = PathSwitchEngine::new(session_id, PathTier::RelayFallback, cfg.switch);
        match cfg.direct_tier {
            PathTier::LanDirect => engine.set_path_available(PathTier::P2pPunch, false),
            PathTier::P2pPunch => engine.set_path_available(PathTier::LanDirect, false),
            PathTier::RelayFallback => {}
        }

        let (cmd_tx, cmd_rx) = mpsc::channel(256);
        let (boot_tx, boot_rx) = oneshot::channel();
        let driver = RoamDriver::new(DriverInit {
            circle_id: circle_id.into(),
            circle_key,
            session_id,
            cfg,
            sock,
            local_addr,
            relay_addr,
            direct_addr,
            engine,
            bootstrap_tx: boot_tx,
        });
        let task = flx_core::spawn_boxed(driver.run(cmd_rx));

        let boot_res = timeout(cfg.rebind_timeout, boot_rx)
            .await
            .map_err(|_| RoamError::Timeout)?
            .map_err(|_| RoamError::SessionClosed)?;
        if let Err(err) = boot_res {
            task.abort();
            return Err(err);
        }

        Ok(Self {
            cmd_tx,
            max_send_wait: cfg.max_send_wait,
            rebind_timeout: cfg.rebind_timeout,
            task,
        })
    }

    /// Send a reliable control frame over the active UDP path and await its authenticated ACK.
    pub async fn send_control(&self, payload: Vec<u8>) -> Result<RoamControlReceipt, RoamError> {
        let (ack_tx, ack_rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::SendControl { payload, ack_tx })
            .await
            .map_err(|_| RoamError::SessionClosed)?;
        timeout(self.max_send_wait + Duration::from_millis(50), ack_rx)
            .await
            .map_err(|_| RoamError::Timeout)?
            .map_err(|_| RoamError::SessionClosed)?
    }

    /// Close the current local UDP socket and bind a brand-new OS UDP port (Wi-Fi <-> 5G roam),
    /// switching proactively to Relay keepalive while concurrently migrating and hole-punching Direct.
    /// Returns the measured handoff duration in milliseconds.
    pub async fn rebind_local_socket(
        &self,
        new_direct_addr: Option<SocketAddr>,
    ) -> Result<u64, RoamError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::RebindLocalSocket {
                new_direct_addr,
                reply_tx,
            })
            .await
            .map_err(|_| RoamError::SessionClosed)?;
        timeout(self.rebind_timeout + Duration::from_millis(50), reply_rx)
            .await
            .map_err(|_| RoamError::Timeout)?
            .map_err(|_| RoamError::SessionClosed)?
    }

    /// Update the remote NAT-punched direct endpoint (e.g., after NAT mapping change/recovery)
    /// without interrupting the active Relay keepalive path. Returns the new `migration_epoch`.
    pub async fn update_direct_endpoint(
        &self,
        new_direct_addr: SocketAddr,
    ) -> Result<u64, RoamError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::UpdateDirectEndpoint {
                new_direct_addr,
                reply_tx,
            })
            .await
            .map_err(|_| RoamError::SessionClosed)?;
        timeout(self.rebind_timeout, reply_rx)
            .await
            .map_err(|_| RoamError::Timeout)?
            .map_err(|_| RoamError::SessionClosed)?
    }

    /// Fetch a consistent live telemetry snapshot from the background driver.
    pub async fn telemetry(&self) -> Result<RoamKeepaliveTelemetry, RoamError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::Telemetry(tx))
            .await
            .map_err(|_| RoamError::SessionClosed)?;
        rx.await.map_err(|_| RoamError::SessionClosed)
    }
}

impl Drop for RoamKeepaliveSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Bind a raw ephemeral loopback UDP socket (helper for NAT/rebind integration tests).
pub async fn bind_ephemeral_loopback_udp() -> io::Result<UdpSocket> {
    UdpSocket::bind("127.0.0.1:0").await
}
