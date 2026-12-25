//! Internal async driver loop for `MeshIcmpPeer`: Direct UDP P2P + `<= 1.5s` TLS/443 Relay
//! failover + background hole-punch auto-upgrade + user-space self echo + Subnet Router SNAT.

use std::io::Error;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use flx_core::VecMap;
use flx_core::routing::trie::IpCidr;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Interval, MissedTickBehavior};

use super::packet::{
    ICMP_ECHO_REQUEST, build_echo_reply_for_request, build_ipv4_icmp_echo, decode_udp_probe,
    encode_udp_probe, open_mesh_l3_packet, parse_ipv4_icmp_echo, seal_mesh_l3_packet,
};
use super::snat::IcmpSnatTable;
use super::tls_relay_client::{TlsDerpReader, TlsDerpWriter};
use super::transport_types::{
    MeshIcmpPath, MeshIcmpPingResult, MeshIcmpTelemetry, MeshIcmpTransportConfig,
};

pub(super) enum PeerCmd {
    Ping {
        target_ip: Ipv4Addr,
        icmp_id: u16,
        icmp_seq: u16,
        payload: Vec<u8>,
        reply_tx: oneshot::Sender<Result<MeshIcmpPingResult, Error>>,
    },
    SetDirectAddr(Option<SocketAddr>),
    Telemetry(oneshot::Sender<MeshIcmpTelemetry>),
}

struct PendingPing {
    target_ip: Ipv4Addr,
    payload: Vec<u8>,
    raw_request: Vec<u8>,
    started: Instant,
    tried_relay: bool,
    failover_occurred: bool,
    reply_tx: oneshot::Sender<Result<MeshIcmpPingResult, Error>>,
}

pub(super) struct SnatReplyReady {
    raw_lan_reply: Vec<u8>,
    reply_path: MeshIcmpPath,
}

pub(super) struct PeerDriver {
    cfg: MeshIcmpTransportConfig,
    udp: UdpSocket,
    relay_wr: TlsDerpWriter,
    active_path: MeshIcmpPath,
    direct_addr: Option<SocketAddr>,
    failover_timeout: Duration,
    advertised_cidrs: Vec<IpCidr>,
    snat_table: IcmpSnatTable,
    pending_pings: VecMap<(u16, u16), PendingPing>,
    pending_probe_nonce: Option<[u8; 8]>,
    last_probe_sent: Instant,
    direct_pong_streak: u32,
    snat_done_tx: mpsc::Sender<SnatReplyReady>,
    tel: MeshIcmpTelemetry,
}

impl PeerDriver {
    pub(super) fn new(
        cfg: MeshIcmpTransportConfig,
        udp: UdpSocket,
        relay_wr: TlsDerpWriter,
        snat_done_tx: mpsc::Sender<SnatReplyReady>,
    ) -> Self {
        let initial_path = if cfg.direct_peer_addr.is_some() {
            MeshIcmpPath::DirectUdp
        } else {
            MeshIcmpPath::TlsRelay
        };
        let advertised_cidrs = cfg
            .advertised_local_subnets
            .iter()
            .filter_map(|s| IpCidr::parse(s.trim()))
            .collect();
        let direct_addr = cfg.direct_peer_addr;
        let failover_timeout = cfg.effective_failover_timeout();
        let tel = MeshIcmpTelemetry {
            active_path: Some(initial_path),
            ..MeshIcmpTelemetry::default()
        };
        Self {
            cfg,
            udp,
            relay_wr,
            active_path: initial_path,
            direct_addr,
            failover_timeout,
            advertised_cidrs,
            snat_table: IcmpSnatTable::default(),
            pending_pings: VecMap::new(),
            pending_probe_nonce: None,
            last_probe_sent: Instant::now() - Duration::from_secs(1),
            direct_pong_streak: 0,
            snat_done_tx,
            tel,
        }
    }

    async fn send_l3_via(&mut self, path: MeshIcmpPath, ip_packet: &[u8]) -> Result<(), Error> {
        let wire = seal_mesh_l3_packet(
            &self.cfg.local_peer_key,
            &self.cfg.remote_peer_key,
            &self.cfg.e2ee_key,
            ip_packet,
        )?;
        match (path, self.direct_addr) {
            (MeshIcmpPath::DirectUdp, Some(addr)) => {
                self.udp.send_to(&wire, addr).await?;
                self.tel.direct_packets_tx = self.tel.direct_packets_tx.saturating_add(1);
                Ok(())
            }
            _ => {
                self.relay_wr
                    .send_encrypted(self.cfg.remote_peer_key, &self.cfg.e2ee_key, &wire)
                    .await?;
                self.tel.relay_packets_tx = self.tel.relay_packets_tx.saturating_add(1);
                Ok(())
            }
        }
    }

    async fn handle_inbound_l3(
        &mut self,
        arrival_path: MeshIcmpPath,
        udp_src: Option<SocketAddr>,
        wire: &[u8],
    ) {
        let Ok((src_peer, raw_ip)) =
            open_mesh_l3_packet(&self.cfg.local_peer_key, &self.cfg.e2ee_key, wire)
        else {
            return;
        };
        if src_peer != self.cfg.remote_peer_key {
            return;
        }
        match arrival_path {
            MeshIcmpPath::DirectUdp => {
                self.tel.direct_packets_rx = self.tel.direct_packets_rx.saturating_add(1);
                if let Some(src) = udp_src {
                    self.direct_addr = Some(src);
                }
            }
            MeshIcmpPath::TlsRelay => {
                self.tel.relay_packets_rx = self.tel.relay_packets_rx.saturating_add(1);
            }
        }
        let Ok(parsed) = parse_ipv4_icmp_echo(&raw_ip) else {
            return;
        };
        if !parsed.checksums_valid() {
            return;
        }
        if parsed.is_reply() {
            if let Some(waiter) = self
                .pending_pings
                .remove(&(parsed.identifier, parsed.sequence))
            {
                let rtt_us = waiter.started.elapsed().as_micros().min(u64::MAX as u128) as u64;
                let _ = waiter.reply_tx.send(Ok(MeshIcmpPingResult {
                    target_ip: waiter.target_ip,
                    reply_src_ip: parsed.src_ip,
                    reply_dst_ip: parsed.dst_ip,
                    icmp_id: parsed.identifier,
                    icmp_seq: parsed.sequence,
                    rtt_us,
                    rtt_ms: (rtt_us / 1_000).min(u32::MAX as u64) as u32,
                    path_used: arrival_path,
                    failover_occurred: waiter.failover_occurred,
                    checksums_valid: parsed.checksums_valid(),
                    payload_matched: parsed.payload == waiter.payload,
                    raw_reply: raw_ip,
                }));
            }
            return;
        }
        if !parsed.is_request() {
            return;
        }
        if parsed.dst_ip == self.cfg.local_virtual_ip && self.cfg.enable_userspace_self_echo {
            if let Some(reply) = build_echo_reply_for_request(&raw_ip, 64) {
                let _ = self.send_l3_via(arrival_path, &reply).await;
                self.tel.self_echo_replies = self.tel.self_echo_replies.saturating_add(1);
            }
            return;
        }
        let matches_subnet = self
            .advertised_cidrs
            .iter()
            .any(|c| c.contains(IpAddr::V4(parsed.dst_ip)));
        if matches_subnet
            && let Some(exit_lan_ip) = self.cfg.exit_lan_ip
            && let Some(forwarder) = self.cfg.icmp_forwarder.clone()
            && let Some((_local_id, snat_req)) =
                self.snat_table
                    .snat_outbound_request(&raw_ip, exit_lan_ip, Instant::now())
        {
            self.tel.snat_forwarded = self.tel.snat_forwarded.saturating_add(1);
            let done_tx = self.snat_done_tx.clone();
            let dst_ip = parsed.dst_ip;
            flx_core::spawn_boxed(async move {
                if let Ok(lan_reply) = forwarder
                    .forward_echo(&snat_req, dst_ip, Duration::from_secs(2))
                    .await
                {
                    let _ = done_tx
                        .send(SnatReplyReady {
                            raw_lan_reply: lan_reply,
                            reply_path: arrival_path,
                        })
                        .await;
                }
            });
        }
    }

    async fn on_udp_datagram(&mut self, buf: &[u8], src: SocketAddr) {
        if let Some((is_pong, peer_key, nonce)) = decode_udp_probe(buf) {
            if peer_key != self.cfg.remote_peer_key {
                return;
            }
            if !is_pong {
                let pong = encode_udp_probe(true, &self.cfg.local_peer_key, nonce);
                let _ = self.udp.send_to(&pong, src).await;
            } else if self.pending_probe_nonce == Some(nonce) {
                self.pending_probe_nonce = None;
                self.tel.direct_pongs_rx = self.tel.direct_pongs_rx.saturating_add(1);
                self.direct_pong_streak = self.direct_pong_streak.saturating_add(1);
                if self.active_path == MeshIcmpPath::TlsRelay
                    && self.direct_pong_streak >= self.cfg.direct_upgrade_streak.max(1)
                {
                    self.active_path = MeshIcmpPath::DirectUdp;
                    self.tel.active_path = Some(MeshIcmpPath::DirectUdp);
                    self.tel.upgrades_to_direct = self.tel.upgrades_to_direct.saturating_add(1);
                    self.direct_pong_streak = 0;
                }
            }
            return;
        }
        self.handle_inbound_l3(MeshIcmpPath::DirectUdp, Some(src), buf)
            .await;
    }

    async fn on_tick(&mut self) {
        let now = Instant::now();
        let due_keys: Vec<(u16, u16)> = self
            .pending_pings
            .iter()
            .filter(|(_, p)| {
                !p.tried_relay && now.saturating_duration_since(p.started) >= self.failover_timeout
            })
            .map(|(k, _)| *k)
            .collect();
        if !due_keys.is_empty() {
            let mut failover_elapsed_ms = 0u64;
            if self.active_path == MeshIcmpPath::DirectUdp {
                self.active_path = MeshIcmpPath::TlsRelay;
                self.tel.active_path = Some(MeshIcmpPath::TlsRelay);
                self.tel.failovers_to_relay = self.tel.failovers_to_relay.saturating_add(1);
                self.direct_pong_streak = 0;
            }
            for key in due_keys {
                if let Some(item) = self.pending_pings.get_mut(&key) {
                    item.tried_relay = true;
                    item.failover_occurred = true;
                    failover_elapsed_ms = item.started.elapsed().as_millis() as u64;
                    let req = item.raw_request.clone();
                    let _ = self.send_l3_via(MeshIcmpPath::TlsRelay, &req).await;
                }
            }
            self.tel.last_failover_ms = Some(failover_elapsed_ms);
        }

        if self.active_path == MeshIcmpPath::TlsRelay
            && let Some(direct) = self.direct_addr
            && now.saturating_duration_since(self.last_probe_sent)
                >= self.cfg.direct_upgrade_probe_interval
        {
            if self.pending_probe_nonce.is_some() {
                self.direct_pong_streak = 0;
            }
            let mut nonce = [0u8; 8];
            if getrandom::fill(&mut nonce).is_ok() {
                let ping = encode_udp_probe(false, &self.cfg.local_peer_key, nonce);
                if self.udp.send_to(&ping, direct).await.is_ok() {
                    self.pending_probe_nonce = Some(nonce);
                    self.last_probe_sent = now;
                    self.tel.direct_probes_sent = self.tel.direct_probes_sent.saturating_add(1);
                }
            }
        }
    }

    pub(super) async fn run(
        mut self,
        mut relay_rd: TlsDerpReader,
        mut cmd_rx: mpsc::Receiver<PeerCmd>,
        mut snat_done_rx: mpsc::Receiver<SnatReplyReady>,
    ) {
        let mut ticker: Interval = tokio::time::interval(Duration::from_millis(20));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut udp_buf = [0u8; 4096];

        loop {
            tokio::select! {
                res = self.udp.recv_from(&mut udp_buf) => {
                    match res {
                        Ok((n, src)) => self.on_udp_datagram(&udp_buf[..n], src).await,
                        Err(_) => break,
                    }
                }
                res = relay_rd.recv_encrypted(&self.cfg.e2ee_key, Duration::from_secs(300)) => {
                    match res {
                        Ok((_, wire)) => self.handle_inbound_l3(MeshIcmpPath::TlsRelay, None, &wire).await,
                        Err(_) => break,
                    }
                }
                Some(snat_ready) = snat_done_rx.recv() => {
                    if let Some(rev_reply) = self
                        .snat_table
                        .reverse_nat_inbound_reply(&snat_ready.raw_lan_reply, Instant::now())
                    {
                        let _ = self.send_l3_via(snat_ready.reply_path, &rev_reply).await;
                        self.tel.snat_replies = self.tel.snat_replies.saturating_add(1);
                    }
                }
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(PeerCmd::Ping { target_ip, icmp_id, icmp_seq, payload, reply_tx }) => {
                            let req = build_ipv4_icmp_echo(
                                self.cfg.local_virtual_ip,
                                target_ip,
                                ICMP_ECHO_REQUEST,
                                icmp_id,
                                icmp_seq,
                                64,
                                &payload,
                            );
                            let tried_relay = self.active_path == MeshIcmpPath::TlsRelay;
                            let path = self.active_path;
                            self.pending_pings.insert(
                                (icmp_id, icmp_seq),
                                PendingPing {
                                    target_ip,
                                    payload,
                                    raw_request: req.clone(),
                                    started: Instant::now(),
                                    tried_relay,
                                    failover_occurred: false,
                                    reply_tx,
                                },
                            );
                            let _ = self.send_l3_via(path, &req).await;
                        }
                        Some(PeerCmd::SetDirectAddr(addr)) => {
                            self.direct_addr = addr;
                            self.direct_pong_streak = 0;
                        }
                        Some(PeerCmd::Telemetry(tx)) => {
                            let _ = tx.send(self.tel);
                        }
                        None => break,
                    }
                }
                _ = ticker.tick() => self.on_tick().await,
            }
        }
    }
}
