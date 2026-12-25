//! Core async event loop and inbound RX handlers for `ZeroVpsMeshSession`.

use std::io::Error;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use flx_core::VecMap;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Interval, MissedTickBehavior};

use crate::icmp_tunnel::{build_echo_reply_for_request, parse_ipv4_icmp_echo};
use crate::stun_client::NatType;

use super::crypto::{
    ZERO_VPS_KIND_L3_PACKET, ZERO_VPS_KIND_PUNCH_PING, ZERO_VPS_KIND_PUNCH_PONG,
    ZERO_VPS_KIND_RENDEZVOUS, ZeroVpsCircleCrypto,
};
use super::discovery::{PunchProbePayload, RendezvousAnnouncement};
use super::serverless_relay::ServerlessRelayClient;
use super::session::{
    ZeroVpsPingResult, ZeroVpsSessionConfig, ZeroVpsTransportStatus, ZeroVpsTransportTier,
};
use super::session_cmds::unwrap_l3_sender;

pub(super) enum DriverCmd {
    AnnounceNow,
    Ping {
        target: String,
        icmp_id: u16,
        icmp_seq: u16,
        payload: Vec<u8>,
        reply_tx: oneshot::Sender<Result<ZeroVpsPingResult, Error>>,
    },
    ForwardRawL3 {
        raw_ipv4: Vec<u8>,
        reply_tx: oneshot::Sender<Result<Vec<u8>, Error>>,
    },
    SetPeerDirectOverride {
        node_id: String,
        addr: Option<SocketAddr>,
        tier: ZeroVpsTransportTier,
    },
    Status(oneshot::Sender<ZeroVpsTransportStatus>),
}

pub(super) struct PeerState {
    pub(super) node_id: String,
    pub(super) virtual_ip: Ipv4Addr,
    pub(super) lan_v4: Option<SocketAddr>,
    pub(super) srflx_v4: Option<SocketAddr>,
    pub(super) global_v6: Option<SocketAddr>,
    pub(super) nat_type: NatType,
    pub(super) active_tier: ZeroVpsTransportTier,
    pub(super) direct_addr: Option<SocketAddr>,
    pub(super) last_rtt_ms: Option<u32>,
    pub(super) pending_punch_nonce: Option<[u8; 8]>,
    pub(super) punch_streak: u32,
    pub(super) last_punch_sent: Instant,
}

pub(super) enum PendingReply {
    Ping {
        target_node_id: String,
        target_ip: Ipv4Addr,
        payload: Vec<u8>,
        reply_tx: oneshot::Sender<Result<ZeroVpsPingResult, Error>>,
    },
    RawL3 {
        reply_tx: oneshot::Sender<Result<Vec<u8>, Error>>,
    },
}

pub(super) struct PendingIcmp {
    pub(super) dst_node_id: String,
    pub(super) raw_request: Vec<u8>,
    pub(super) started: Instant,
    pub(super) tried_relay: bool,
    pub(super) failover_occurred: bool,
    pub(super) reply: PendingReply,
}

pub(super) struct ZeroVpsDriver {
    pub(super) cfg: ZeroVpsSessionConfig,
    pub(super) crypto: ZeroVpsCircleCrypto,
    pub(super) udp_v4: UdpSocket,
    pub(super) udp_v6: Option<UdpSocket>,
    pub(super) local_udp_v4: SocketAddr,
    pub(super) local_lan_v4: Option<SocketAddr>,
    pub(super) stun_reflexive_v4: Option<SocketAddr>,
    pub(super) local_global_v6: Option<SocketAddr>,
    pub(super) nat_type: NatType,
    pub(super) stun_best_rtt_ms: Option<u32>,
    pub(super) relay: ServerlessRelayClient,
    pub(super) inbox_topic: String,
    pub(super) failover_timeout: Duration,
    pub(super) peers: VecMap<String, PeerState>,
    pub(super) pending: VecMap<(u16, u16), PendingIcmp>,
    pub(super) last_announce: Instant,
    pub(super) direct_packets_tx: u64,
    pub(super) direct_packets_rx: u64,
    pub(super) relay_packets_tx: u64,
    pub(super) relay_packets_rx: u64,
    pub(super) failovers_to_relay: u64,
    pub(super) upgrades_to_direct: u64,
    pub(super) last_failover_ms: Option<u64>,
    pub(super) self_echo_replies: u64,
}

impl ZeroVpsDriver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        cfg: ZeroVpsSessionConfig,
        crypto: ZeroVpsCircleCrypto,
        udp_v4: UdpSocket,
        udp_v6: Option<UdpSocket>,
        local_udp_v4: SocketAddr,
        local_lan_v4: Option<SocketAddr>,
        stun_reflexive_v4: Option<SocketAddr>,
        local_global_v6: Option<SocketAddr>,
        nat_type: NatType,
        stun_best_rtt_ms: Option<u32>,
        relay: ServerlessRelayClient,
        inbox_topic: String,
    ) -> Self {
        let failover_timeout = cfg.effective_failover_timeout();
        Self {
            cfg,
            crypto,
            udp_v4,
            udp_v6,
            local_udp_v4,
            local_lan_v4,
            stun_reflexive_v4,
            local_global_v6,
            nat_type,
            stun_best_rtt_ms,
            relay,
            inbox_topic,
            failover_timeout,
            peers: VecMap::new(),
            pending: VecMap::new(),
            last_announce: Instant::now() - Duration::from_secs(30),
            direct_packets_tx: 0,
            direct_packets_rx: 0,
            relay_packets_tx: 0,
            relay_packets_rx: 0,
            failovers_to_relay: 0,
            upgrades_to_direct: 0,
            last_failover_ms: None,
            self_echo_replies: 0,
        }
    }

    pub(super) async fn run(mut self, mut cmd_rx: mpsc::Receiver<DriverCmd>) {
        let mut tick: Interval = tokio::time::interval(Duration::from_millis(25));
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut buf4 = [0u8; 4096];
        let mut buf6 = [0u8; 4096];

        loop {
            tokio::select! {
                res = self.udp_v4.recv_from(&mut buf4) => {
                    match res {
                        Ok((n, src)) => self.on_udp_datagram(&buf4[..n], src).await,
                        Err(_) => break,
                    }
                }
                res = recv_optional_v6(&self.udp_v6, &mut buf6) => {
                    if let Some(Ok((n, src))) = res {
                        self.on_udp_datagram(&buf6[..n], src).await;
                    }
                }
                msg = self.relay.recv() => {
                    let Some(m) = msg else { break };
                    self.on_relay_message(&m.topic, &m.payload).await;
                }
                cmd = cmd_rx.recv() => {
                    let Some(c) = cmd else { break };
                    self.on_cmd(c).await;
                }
                _ = tick.tick() => self.on_tick().await,
            }
        }
    }

    async fn on_relay_message(&mut self, topic: &str, payload: &[u8]) {
        let Ok((kind, plain)) = self.crypto.open(topic, payload) else {
            return;
        };
        if kind == ZERO_VPS_KIND_RENDEZVOUS && topic == self.crypto.rendezvous_topic() {
            let Some(ann) = RendezvousAnnouncement::decode(&plain) else {
                return;
            };
            if ann.node_id == self.cfg.node_id {
                return;
            }
            let is_new = !self.peers.contains_key(&ann.node_id);
            let node_id = ann.node_id.clone();
            if let Some(p) = self.peers.get_mut(&node_id) {
                p.virtual_ip = ann.virtual_ip;
                p.lan_v4 = ann.lan_v4;
                p.srflx_v4 = ann.srflx_v4;
                p.global_v6 = ann.global_v6;
                p.nat_type = ann.nat_type;
            } else {
                self.peers.insert(
                    node_id.clone(),
                    PeerState {
                        node_id: node_id.clone(),
                        virtual_ip: ann.virtual_ip,
                        lan_v4: ann.lan_v4,
                        srflx_v4: ann.srflx_v4,
                        global_v6: ann.global_v6,
                        nat_type: ann.nat_type,
                        active_tier: ZeroVpsTransportTier::ServerlessE2eRelay,
                        direct_addr: None,
                        last_rtt_ms: None,
                        pending_punch_nonce: None,
                        punch_streak: 0,
                        last_punch_sent: Instant::now() - Duration::from_secs(10),
                    },
                );
            }
            if is_new {
                self.publish_announcement().await;
                self.send_udp_punch(&node_id).await;
            }
            return;
        }
        if kind == ZERO_VPS_KIND_L3_PACKET && topic == self.inbox_topic {
            self.relay_packets_rx = self.relay_packets_rx.saturating_add(1);
            self.handle_inbound_l3(ZeroVpsTransportTier::ServerlessE2eRelay, None, &plain)
                .await;
        }
    }

    async fn on_udp_datagram(&mut self, buf: &[u8], src: SocketAddr) {
        let Ok((kind, plain)) = self.crypto.open_udp(buf) else {
            return;
        };
        let tier = self.classify_udp_tier(src);
        match kind {
            ZERO_VPS_KIND_PUNCH_PING => {
                let Some(probe) = PunchProbePayload::decode(&plain) else {
                    return;
                };
                if probe.sender_node_id == self.cfg.node_id {
                    return;
                }
                let pong = PunchProbePayload {
                    sender_node_id: self.cfg.node_id.clone(),
                    nonce: probe.nonce,
                };
                let pbytes = pong.encode();
                if let Ok(wire) = self.crypto.seal_udp(ZERO_VPS_KIND_PUNCH_PONG, &pbytes) {
                    let _ = self.send_udp_raw(&wire, src).await;
                }
                if let Some(p) = self.peers.get_mut(&probe.sender_node_id)
                    && p.direct_addr.is_none()
                {
                    p.direct_addr = Some(src);
                }
            }
            ZERO_VPS_KIND_PUNCH_PONG => {
                let Some(pong) = PunchProbePayload::decode(&plain) else {
                    return;
                };
                if let Some(p) = self.peers.get_mut(&pong.sender_node_id)
                    && p.pending_punch_nonce == Some(pong.nonce)
                {
                    p.pending_punch_nonce = None;
                    p.direct_addr = Some(src);
                    p.punch_streak = p.punch_streak.saturating_add(1);
                    if p.active_tier == ZeroVpsTransportTier::ServerlessE2eRelay
                        && p.punch_streak >= self.cfg.direct_upgrade_streak.max(1)
                    {
                        p.active_tier = tier;
                        p.punch_streak = 0;
                        self.upgrades_to_direct = self.upgrades_to_direct.saturating_add(1);
                    }
                }
            }
            ZERO_VPS_KIND_L3_PACKET => {
                self.direct_packets_rx = self.direct_packets_rx.saturating_add(1);
                self.handle_inbound_l3(tier, Some(src), &plain).await;
            }
            _ => {}
        }
    }

    async fn handle_inbound_l3(
        &mut self,
        arrival_tier: ZeroVpsTransportTier,
        udp_src: Option<SocketAddr>,
        framed: &[u8],
    ) {
        let Some((sender_node_id, raw_ip)) = unwrap_l3_sender(framed) else {
            return;
        };
        if let Some(src) = udp_src
            && let Some(p) = self.peers.get_mut(&sender_node_id)
        {
            p.direct_addr = Some(src);
        }
        let Ok(parsed) = parse_ipv4_icmp_echo(raw_ip) else {
            return;
        };
        if !parsed.checksums_valid() {
            return;
        }
        if parsed.is_reply() {
            if let Some(waiter) = self.pending.remove(&(parsed.identifier, parsed.sequence)) {
                let rtt_us = waiter.started.elapsed().as_micros().min(u64::MAX as u128) as u64;
                let rtt_ms = (rtt_us / 1_000).min(u32::MAX as u64) as u32;
                if let Some(p) = self.peers.get_mut(&waiter.dst_node_id) {
                    p.last_rtt_ms = Some(rtt_ms);
                }
                match waiter.reply {
                    PendingReply::Ping {
                        target_node_id,
                        target_ip,
                        payload,
                        reply_tx,
                    } => {
                        let _ = reply_tx.send(Ok(ZeroVpsPingResult {
                            target_node_id,
                            target_ip,
                            reply_src_ip: parsed.src_ip,
                            reply_dst_ip: parsed.dst_ip,
                            icmp_id: parsed.identifier,
                            icmp_seq: parsed.sequence,
                            rtt_us,
                            rtt_ms,
                            transport_tier: arrival_tier,
                            relay_provider: self.relay.provider_url().to_string(),
                            failover_occurred: waiter.failover_occurred,
                            checksums_valid: parsed.checksums_valid(),
                            payload_matched: parsed.payload == payload,
                            raw_reply: raw_ip.to_vec(),
                        }));
                    }
                    PendingReply::RawL3 { reply_tx } => {
                        let _ = reply_tx.send(Ok(raw_ip.to_vec()));
                    }
                }
            }
            return;
        }
        if parsed.is_request()
            && parsed.dst_ip == self.cfg.local_virtual_ip
            && self.cfg.enable_userspace_self_echo
            && let Some(reply) = build_echo_reply_for_request(raw_ip, 64)
        {
            let _ = self
                .send_l3_to_peer(&sender_node_id, arrival_tier, udp_src, &reply)
                .await;
            self.self_echo_replies = self.self_echo_replies.saturating_add(1);
        }
    }
}

async fn recv_optional_v6(
    sock: &Option<UdpSocket>,
    buf: &mut [u8],
) -> Option<Result<(usize, SocketAddr), Error>> {
    match sock {
        Some(s) => Some(s.recv_from(buf).await),
        None => std::future::pending().await,
    }
}
