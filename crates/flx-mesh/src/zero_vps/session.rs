//! Public configuration, status, ping receipt, and async handle (`ZeroVpsMeshSession`)
//! for the 4-Tier Zero-VPS Mesh Transport (LAN UDP -> IPv6 Direct -> STUN P2P -> Serverless E2E Relay).

use std::io::{Error, ErrorKind};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use rustls::pki_types::CertificateDer;
use serde::Serialize;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::icmp_tunnel::{DEFAULT_MESH_ICMP_FAILOVER_MS, MAX_MESH_ICMP_FAILOVER_MS};
use crate::stun_client::NatType;

use super::DEFAULT_SERVERLESS_RELAY_URLS;
use super::crypto::ZeroVpsCircleCrypto;
use super::discovery::{
    DEFAULT_ZERO_VPS_STUN_SERVERS, discover_global_ipv6, discover_physical_ipv4,
    probe_public_stun_parallel,
};
use super::serverless_relay::connect_serverless_relay_pool;
use super::session_driver::{DriverCmd, ZeroVpsDriver};
use super::tls_roots::{SocketProtectFn, bind_protected_udp};

/// Active transport tier used for a peer link or ICMP echo roundtrip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ZeroVpsTransportTier {
    LanUdp,
    Ipv6Direct,
    StunP2p,
    ServerlessE2eRelay,
}

impl ZeroVpsTransportTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LanUdp => "lan_udp",
            Self::Ipv6Direct => "ipv6_direct",
            Self::StunP2p => "stun_p2p",
            Self::ServerlessE2eRelay => "serverless_e2e_relay",
        }
    }
}

/// Configuration for a live `ZeroVpsMeshSession`.
#[derive(Clone)]
pub struct ZeroVpsSessionConfig {
    pub node_id: String,
    pub local_virtual_ip: Ipv4Addr,
    pub circle_secret: String,
    pub relay_urls: Vec<String>,
    pub stun_servers: Vec<(String, u16)>,
    pub failover_timeout: Duration,
    pub direct_upgrade_interval: Duration,
    pub direct_upgrade_streak: u32,
    pub enable_userspace_self_echo: bool,
    pub connect_timeout: Duration,
    pub stun_timeout: Duration,
    pub custom_ca_der: Option<CertificateDer<'static>>,
    pub protect_fd: Option<SocketProtectFn>,
    pub bind_v4_override: Option<SocketAddr>,
    pub enable_ipv6: bool,
}

impl std::fmt::Debug for ZeroVpsSessionConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZeroVpsSessionConfig")
            .field("node_id", &self.node_id)
            .field("local_virtual_ip", &self.local_virtual_ip)
            .field("relay_urls", &self.relay_urls)
            .field("stun_servers", &self.stun_servers)
            .field("failover_timeout", &self.failover_timeout)
            .finish()
    }
}

impl ZeroVpsSessionConfig {
    pub fn new(
        node_id: impl Into<String>,
        local_virtual_ip: Ipv4Addr,
        circle_secret: impl Into<String>,
    ) -> Self {
        Self {
            node_id: node_id.into(),
            local_virtual_ip,
            circle_secret: circle_secret.into(),
            relay_urls: DEFAULT_SERVERLESS_RELAY_URLS
                .iter()
                .map(|(u, _)| (*u).to_string())
                .collect(),
            stun_servers: DEFAULT_ZERO_VPS_STUN_SERVERS
                .iter()
                .map(|(h, p)| ((*h).to_string(), *p))
                .collect(),
            failover_timeout: Duration::from_millis(DEFAULT_MESH_ICMP_FAILOVER_MS),
            direct_upgrade_interval: Duration::from_millis(400),
            direct_upgrade_streak: 2,
            enable_userspace_self_echo: true,
            connect_timeout: Duration::from_secs(6),
            stun_timeout: Duration::from_millis(1200),
            custom_ca_der: None,
            protect_fd: None,
            bind_v4_override: None,
            enable_ipv6: true,
        }
    }

    pub fn effective_failover_timeout(&self) -> Duration {
        let ms = (self.failover_timeout.as_millis() as u64).clamp(50, MAX_MESH_ICMP_FAILOVER_MS);
        Duration::from_millis(ms)
    }
}

/// Discovered remote peer transport state inside a live Zero-VPS circle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ZeroVpsPeerStatus {
    pub node_id: String,
    pub virtual_ip: Ipv4Addr,
    pub lan_v4: Option<SocketAddr>,
    pub srflx_v4: Option<SocketAddr>,
    pub global_v6: Option<SocketAddr>,
    pub nat_type: NatType,
    pub active_tier: ZeroVpsTransportTier,
    pub direct_addr: Option<SocketAddr>,
    pub last_rtt_ms: Option<u32>,
}

/// Live transport snapshot emitted by `ZeroVpsMeshSession::transport_status` and `mesh.transport_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ZeroVpsTransportStatus {
    pub active: bool,
    pub zero_vps_mode: bool,
    pub node_id: String,
    pub local_virtual_ip: Ipv4Addr,
    pub circle_topic_hash: String,
    pub local_udp_v4: SocketAddr,
    pub local_lan_v4: Option<SocketAddr>,
    pub stun_reflexive_v4: Option<SocketAddr>,
    pub local_global_v6: Option<SocketAddr>,
    pub nat_type: NatType,
    pub stun_best_rtt_ms: Option<u32>,
    pub serverless_relay_provider: String,
    pub serverless_relay_connect_ms: u32,
    pub direct_packets_tx: u64,
    pub direct_packets_rx: u64,
    pub relay_packets_tx: u64,
    pub relay_packets_rx: u64,
    pub failovers_to_relay: u64,
    pub upgrades_to_direct: u64,
    pub last_failover_ms: Option<u64>,
    pub self_echo_replies: u64,
    pub peers: Vec<ZeroVpsPeerStatus>,
}

/// Verified end-to-end IPv4 ICMP Echo roundtrip receipt over the Zero-VPS Mesh Transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ZeroVpsPingResult {
    pub target_node_id: String,
    pub target_ip: Ipv4Addr,
    pub reply_src_ip: Ipv4Addr,
    pub reply_dst_ip: Ipv4Addr,
    pub icmp_id: u16,
    pub icmp_seq: u16,
    pub rtt_us: u64,
    pub rtt_ms: u32,
    pub transport_tier: ZeroVpsTransportTier,
    pub relay_provider: String,
    pub failover_occurred: bool,
    pub checksums_valid: bool,
    pub payload_matched: bool,
    #[serde(skip)]
    pub raw_reply: Vec<u8>,
}

/// Live async Zero-VPS Mesh Transport session.
#[derive(Debug)]
pub struct ZeroVpsMeshSession {
    pub local_udp_v4: SocketAddr,
    pub stun_reflexive_v4: Option<SocketAddr>,
    pub local_global_v6: Option<SocketAddr>,
    pub relay_provider: String,
    cmd_tx: mpsc::Sender<DriverCmd>,
    task: JoinHandle<()>,
}

impl ZeroVpsMeshSession {
    /// Start a live 4-tier Zero-VPS session (binds physical UDP, probes STUN/IPv6, connects
    /// serverless E2E relay, subscribes to hashed circle/inbox topics, and announces endpoints).
    pub async fn start(cfg: ZeroVpsSessionConfig) -> Result<Self, Error> {
        let crypto = ZeroVpsCircleCrypto::from_secret(cfg.circle_secret.as_bytes())?;
        let physical_v4 = if cfg.bind_v4_override.is_none() {
            discover_physical_ipv4()
        } else {
            None
        };
        let bind_v4 = cfg.bind_v4_override.unwrap_or_else(|| {
            physical_v4
                .map(|ip| SocketAddr::new(ip.into(), 0))
                .unwrap_or_else(|| SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0))
        });
        let udp_v4 = bind_protected_udp(bind_v4, cfg.protect_fd.as_ref()).await?;
        let local_udp_v4 = udp_v4.local_addr()?;
        let local_lan_v4 = physical_v4
            .map(|ip| SocketAddr::new(ip.into(), local_udp_v4.port()))
            .or(Some(local_udp_v4));

        let (udp_v6, local_global_v6) = if cfg.enable_ipv6 {
            if let Some(g6) = discover_global_ipv6() {
                let bind6 = SocketAddr::new(g6.into(), 0);
                match bind_protected_udp(bind6, cfg.protect_fd.as_ref()).await {
                    Ok(s6) => {
                        let a6 = s6.local_addr().ok();
                        (Some(s6), a6)
                    }
                    Err(_) => (None, None),
                }
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        let stun_report = Box::pin(probe_public_stun_parallel(
            &udp_v4,
            &cfg.stun_servers,
            cfg.stun_timeout,
        ))
        .await;
        let stun_reflexive_v4 = stun_report.reflexive_addrs.first().copied();

        let inbox_topic = crypto.peer_inbox_topic(&cfg.node_id);
        let rv_topic = crypto.rendezvous_topic().to_string();
        let topics = vec![rv_topic, inbox_topic.clone()];
        let relay = Box::pin(connect_serverless_relay_pool(
            &cfg.relay_urls,
            &topics,
            &crypto,
            cfg.connect_timeout,
            cfg.custom_ca_der.clone(),
            cfg.protect_fd.clone(),
        ))
        .await?;
        let relay_provider = relay.provider_url().to_string();

        let (cmd_tx, cmd_rx) = mpsc::channel(128);
        let driver = ZeroVpsDriver::new(
            cfg,
            crypto,
            udp_v4,
            udp_v6,
            local_udp_v4,
            local_lan_v4,
            stun_reflexive_v4,
            local_global_v6,
            stun_report.nat_type,
            stun_report.best_rtt_ms,
            relay,
            inbox_topic,
        );
        let task = flx_core::spawn_boxed(driver.run(cmd_rx));
        let session = Self {
            local_udp_v4,
            stun_reflexive_v4,
            local_global_v6,
            relay_provider,
            cmd_tx,
            task,
        };
        let _ = session.announce_now().await;
        Ok(session)
    }

    pub async fn announce_now(&self) -> Result<(), Error> {
        self.cmd_tx
            .send(DriverCmd::AnnounceNow)
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "zero-vps session closed"))
    }

    /// Wait up to `wait` for a peer matching `target` (virtual IP or node ID) to be discovered.
    pub async fn wait_for_peer(
        &self,
        target: &str,
        wait: Duration,
    ) -> Result<ZeroVpsPeerStatus, Error> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let st = self.transport_status().await?;
            if let Some(p) = st
                .peers
                .into_iter()
                .find(|p| p.node_id == target || p.virtual_ip.to_string() == target)
            {
                return Ok(p);
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(Error::new(
                    ErrorKind::NotFound,
                    format!("peer '{target}' not discovered in zero-vps circle"),
                ));
            }
            let _ = self.announce_now().await;
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    }

    /// Send a real IPv4 ICMP Echo Request to `target` (virtual IP or node ID) and await reply.
    pub async fn ping_ipv4(
        &self,
        target: &str,
        icmp_id: u16,
        icmp_seq: u16,
        payload: Vec<u8>,
        wait: Duration,
    ) -> Result<ZeroVpsPingResult, Error> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::Ping {
                target: target.to_string(),
                icmp_id,
                icmp_seq,
                payload,
                reply_tx,
            })
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "zero-vps session closed"))?;
        timeout(wait, reply_rx)
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "zero-vps icmp echo timed out"))?
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "zero-vps icmp reply dropped"))?
    }

    /// Forward an OS/Android TUN raw IPv4 ICMP Echo Request over the encrypted Zero-VPS Mesh
    /// and return the verified raw IPv4 ICMP Echo Reply packet for TUN injection.
    pub async fn forward_raw_l3(
        &self,
        raw_ipv4: Vec<u8>,
        wait: Duration,
    ) -> Result<Vec<u8>, Error> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::ForwardRawL3 { raw_ipv4, reply_tx })
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "zero-vps session closed"))?;
        timeout(wait, reply_rx)
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "zero-vps L3 forward timed out"))?
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "zero-vps L3 reply dropped"))?
    }

    /// Override a peer's direct UDP address & tier (useful for deterministic failover/upgrade tests).
    pub async fn set_peer_direct_override(
        &self,
        node_id: &str,
        addr: Option<SocketAddr>,
        tier: ZeroVpsTransportTier,
    ) -> Result<(), Error> {
        self.cmd_tx
            .send(DriverCmd::SetPeerDirectOverride {
                node_id: node_id.to_string(),
                addr,
                tier,
            })
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "zero-vps session closed"))
    }

    pub async fn transport_status(&self) -> Result<ZeroVpsTransportStatus, Error> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::Status(tx))
            .await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "zero-vps session closed"))?;
        rx.await
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "zero-vps status dropped"))
    }
}

impl Drop for ZeroVpsMeshSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[allow(dead_code)]
fn _unused_ipv6_ref(_: Ipv6Addr) {}
