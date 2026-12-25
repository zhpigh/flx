//! Public handle `MeshIcmpPeer` for end-to-end encrypted cross-subnet IPv4 ICMP tunneling
//! over Direct UDP P2P + automatic `<= 1.5s` TLS/443 Relay failover & auto-upgrade.

use std::io::{Error, ErrorKind};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::tls_relay_client::{TlsDerpReader, TlsDerpWriter};
use super::transport_driver::{PeerCmd, PeerDriver};
use super::transport_types::{MeshIcmpPingResult, MeshIcmpTelemetry, MeshIcmpTransportConfig};

/// Live async Mesh ICMP peer supporting direct UDP P2P, automatic `<= 1.5s` TLS/443 relay
/// failover, automatic UDP hole-punch upgrade, user-space self echo, and Subnet Router SNAT.
#[derive(Debug)]
pub struct MeshIcmpPeer {
    pub local_udp_addr: SocketAddr,
    cmd_tx: mpsc::Sender<PeerCmd>,
    task: JoinHandle<()>,
}

impl MeshIcmpPeer {
    pub async fn start(
        udp: UdpSocket,
        relay_rd: TlsDerpReader,
        relay_wr: TlsDerpWriter,
        cfg: MeshIcmpTransportConfig,
    ) -> Result<Self, Error> {
        let local_udp_addr = udp.local_addr()?;
        let (cmd_tx, cmd_rx) = mpsc::channel(128);
        let (snat_tx, snat_rx) = mpsc::channel(64);
        let driver = PeerDriver::new(cfg, udp, relay_wr, snat_tx);
        let task = flx_core::spawn_boxed(driver.run(relay_rd, cmd_rx, snat_rx));
        Ok(Self {
            local_udp_addr,
            cmd_tx,
            task,
        })
    }

    /// Send a real IPv4 ICMP Echo Request (`type 8`) to `target_ip` and await the verified
    /// Echo Reply (`type 0`) over Direct UDP P2P or automatic `<= 1.5s` TLS relay failover.
    pub async fn ping_ipv4(
        &self,
        target_ip: Ipv4Addr,
        icmp_id: u16,
        icmp_seq: u16,
        payload: Vec<u8>,
        wait: Duration,
    ) -> Result<MeshIcmpPingResult, Error> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(PeerCmd::Ping {
                target_ip,
                icmp_id,
                icmp_seq,
                payload,
                reply_tx,
            })
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "mesh icmp peer closed"))?;
        timeout(wait, reply_rx)
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "mesh icmp echo timed out"))?
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "mesh icmp reply dropped"))?
    }

    pub async fn set_direct_peer_addr(&self, addr: Option<SocketAddr>) -> Result<(), Error> {
        self.cmd_tx
            .send(PeerCmd::SetDirectAddr(addr))
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "mesh icmp peer closed"))
    }

    pub async fn telemetry(&self) -> Result<MeshIcmpTelemetry, Error> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(PeerCmd::Telemetry(tx))
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "mesh icmp peer closed"))?;
        rx.await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "telemetry dropped"))
    }
}

impl Drop for MeshIcmpPeer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
