//! Command dispatch, tick failover/auto-upgrade, and outbound transmission helpers for `ZeroVpsDriver`.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use crate::icmp_tunnel::{ICMP_ECHO_REQUEST, build_ipv4_icmp_echo, parse_ipv4_icmp_echo};

use super::crypto::{ZERO_VPS_KIND_L3_PACKET, ZERO_VPS_KIND_PUNCH_PING, ZERO_VPS_KIND_RENDEZVOUS};
use super::discovery::{PunchProbePayload, RendezvousAnnouncement, now_unix_ms};
use super::session::{ZeroVpsPeerStatus, ZeroVpsTransportStatus, ZeroVpsTransportTier};
use super::session_driver::{DriverCmd, PendingIcmp, PendingReply, ZeroVpsDriver};

impl ZeroVpsDriver {
    pub(super) async fn publish_announcement(&mut self) {
        let ann = RendezvousAnnouncement {
            node_id: self.cfg.node_id.clone(),
            virtual_ip: self.cfg.local_virtual_ip,
            lan_v4: self.local_lan_v4,
            srflx_v4: self.stun_reflexive_v4,
            global_v6: self.local_global_v6,
            nat_type: self.nat_type,
            ts_ms: now_unix_ms(),
        };
        let plain = ann.encode();
        if let Ok(wire) = self.crypto.seal(
            self.crypto.rendezvous_topic(),
            ZERO_VPS_KIND_RENDEZVOUS,
            &plain,
        ) {
            let _ = self
                .relay
                .publish(self.crypto.rendezvous_topic(), wire)
                .await;
            self.last_announce = Instant::now();
        }
    }

    pub(super) async fn send_udp_punch(&mut self, peer_id: &str) {
        let mut nonce = [0u8; 8];
        if getrandom::fill(&mut nonce).is_err() {
            return;
        }
        let targets: Vec<SocketAddr> = {
            let Some(p) = self.peers.get_mut(peer_id) else {
                return;
            };
            p.pending_punch_nonce = Some(nonce);
            p.last_punch_sent = Instant::now();
            let mut list = Vec::new();
            for cand in [
                p.direct_addr,
                p.lan_v4,
                p.global_v6.filter(|_| self.udp_v6.is_some()),
                p.srflx_v4,
            ]
            .into_iter()
            .flatten()
            {
                if !list.contains(&cand) {
                    list.push(cand);
                }
            }
            list
        };
        let plain = PunchProbePayload {
            sender_node_id: self.cfg.node_id.clone(),
            nonce,
        }
        .encode();
        for addr in targets {
            if let Ok(wire) = self.crypto.seal_udp(ZERO_VPS_KIND_PUNCH_PING, &plain) {
                let _ = self.send_udp_raw(&wire, addr).await;
            }
        }
    }

    pub(super) async fn send_udp_raw(&self, wire: &[u8], addr: SocketAddr) -> Result<(), Error> {
        match (addr, &self.udp_v6) {
            (SocketAddr::V6(_), Some(s6)) => {
                s6.send_to(wire, addr).await?;
                Ok(())
            }
            (SocketAddr::V4(_), _) => {
                self.udp_v4.send_to(wire, addr).await?;
                Ok(())
            }
            _ => Err(Error::new(
                ErrorKind::AddrNotAvailable,
                "no IPv6 UDP socket",
            )),
        }
    }

    pub(super) async fn send_l3_to_peer(
        &mut self,
        dst_node_id: &str,
        tier: ZeroVpsTransportTier,
        direct_addr: Option<SocketAddr>,
        raw_ipv4: &[u8],
    ) -> Result<(), Error> {
        let framed = wrap_l3_sender(&self.cfg.node_id, raw_ipv4);
        match (tier, direct_addr) {
            (
                ZeroVpsTransportTier::LanUdp
                | ZeroVpsTransportTier::Ipv6Direct
                | ZeroVpsTransportTier::StunP2p,
                Some(addr),
            ) => {
                let wire = self.crypto.seal_udp(ZERO_VPS_KIND_L3_PACKET, &framed)?;
                self.send_udp_raw(&wire, addr).await?;
                self.direct_packets_tx = self.direct_packets_tx.saturating_add(1);
                Ok(())
            }
            _ => {
                let topic = self.crypto.peer_inbox_topic(dst_node_id);
                let wire = self.crypto.seal(&topic, ZERO_VPS_KIND_L3_PACKET, &framed)?;
                self.relay.publish(&topic, wire).await?;
                self.relay_packets_tx = self.relay_packets_tx.saturating_add(1);
                Ok(())
            }
        }
    }

    pub(super) async fn on_cmd(&mut self, cmd: DriverCmd) {
        match cmd {
            DriverCmd::AnnounceNow => self.publish_announcement().await,
            DriverCmd::Ping {
                target,
                icmp_id,
                icmp_seq,
                payload,
                reply_tx,
            } => {
                let Some((dst_node, dst_ip, tier, direct_addr)) = self.resolve_peer(&target) else {
                    let _ = reply_tx.send(Err(Error::new(
                        ErrorKind::NotFound,
                        format!("zero-vps peer '{target}' not found"),
                    )));
                    return;
                };
                let req = build_ipv4_icmp_echo(
                    self.cfg.local_virtual_ip,
                    dst_ip,
                    ICMP_ECHO_REQUEST,
                    icmp_id,
                    icmp_seq,
                    64,
                    &payload,
                );
                let tried_relay =
                    tier == ZeroVpsTransportTier::ServerlessE2eRelay || direct_addr.is_none();
                self.pending.insert(
                    (icmp_id, icmp_seq),
                    PendingIcmp {
                        dst_node_id: dst_node.clone(),
                        raw_request: req.clone(),
                        started: Instant::now(),
                        tried_relay,
                        failover_occurred: false,
                        reply: PendingReply::Ping {
                            target_node_id: dst_node.clone(),
                            target_ip: dst_ip,
                            payload,
                            reply_tx,
                        },
                    },
                );
                let _ = self
                    .send_l3_to_peer(&dst_node, tier, direct_addr, &req)
                    .await;
            }
            DriverCmd::ForwardRawL3 { raw_ipv4, reply_tx } => {
                let Ok(parsed) = parse_ipv4_icmp_echo(&raw_ipv4) else {
                    let _ = reply_tx.send(Err(Error::new(
                        ErrorKind::InvalidInput,
                        "only valid IPv4 ICMP Echo requests can be forwarded",
                    )));
                    return;
                };
                if !parsed.is_request() || !parsed.checksums_valid() {
                    let _ = reply_tx.send(Err(Error::new(
                        ErrorKind::InvalidInput,
                        "invalid IPv4 ICMP Echo request",
                    )));
                    return;
                }
                let dst_str = parsed.dst_ip.to_string();
                let Some((dst_node, _, tier, direct_addr)) = self.resolve_peer(&dst_str) else {
                    let _ = reply_tx.send(Err(Error::new(
                        ErrorKind::NotFound,
                        format!("no zero-vps peer owns {dst_str}"),
                    )));
                    return;
                };
                let tried_relay =
                    tier == ZeroVpsTransportTier::ServerlessE2eRelay || direct_addr.is_none();
                self.pending.insert(
                    (parsed.identifier, parsed.sequence),
                    PendingIcmp {
                        dst_node_id: dst_node.clone(),
                        raw_request: raw_ipv4.clone(),
                        started: Instant::now(),
                        tried_relay,
                        failover_occurred: false,
                        reply: PendingReply::RawL3 { reply_tx },
                    },
                );
                let _ = self
                    .send_l3_to_peer(&dst_node, tier, direct_addr, &raw_ipv4)
                    .await;
            }
            DriverCmd::SetPeerDirectOverride {
                node_id,
                addr,
                tier,
            } => {
                if let Some(p) = self.peers.get_mut(&node_id) {
                    p.direct_addr = addr;
                    p.active_tier = tier;
                    p.punch_streak = 0;
                }
            }
            DriverCmd::Status(tx) => {
                let peers = self
                    .peers
                    .values()
                    .map(|p| ZeroVpsPeerStatus {
                        node_id: p.node_id.clone(),
                        virtual_ip: p.virtual_ip,
                        lan_v4: p.lan_v4,
                        srflx_v4: p.srflx_v4,
                        global_v6: p.global_v6,
                        nat_type: p.nat_type,
                        active_tier: p.active_tier,
                        direct_addr: p.direct_addr,
                        last_rtt_ms: p.last_rtt_ms,
                    })
                    .collect();
                let _ = tx.send(ZeroVpsTransportStatus {
                    active: true,
                    zero_vps_mode: true,
                    node_id: self.cfg.node_id.clone(),
                    local_virtual_ip: self.cfg.local_virtual_ip,
                    circle_topic_hash: self.crypto.circle_topic().to_string(),
                    local_udp_v4: self.local_udp_v4,
                    local_lan_v4: self.local_lan_v4,
                    stun_reflexive_v4: self.stun_reflexive_v4,
                    local_global_v6: self.local_global_v6,
                    nat_type: self.nat_type,
                    stun_best_rtt_ms: self.stun_best_rtt_ms,
                    serverless_relay_provider: self.relay.provider_url().to_string(),
                    serverless_relay_connect_ms: self.relay.connect_rtt_ms(),
                    direct_packets_tx: self.direct_packets_tx,
                    direct_packets_rx: self.direct_packets_rx,
                    relay_packets_tx: self.relay_packets_tx,
                    relay_packets_rx: self.relay_packets_rx,
                    failovers_to_relay: self.failovers_to_relay,
                    upgrades_to_direct: self.upgrades_to_direct,
                    last_failover_ms: self.last_failover_ms,
                    self_echo_replies: self.self_echo_replies,
                    peers,
                });
            }
        }
    }

    pub(super) async fn on_tick(&mut self) {
        let now = Instant::now();
        let due_keys: Vec<(u16, u16)> = self
            .pending
            .iter()
            .filter(|(_, p)| {
                !p.tried_relay && now.saturating_duration_since(p.started) >= self.failover_timeout
            })
            .map(|(k, _)| *k)
            .collect();
        for key in due_keys {
            let failover_job = self.pending.get_mut(&key).map(|item| {
                item.tried_relay = true;
                item.failover_occurred = true;
                let elapsed = item.started.elapsed().as_millis() as u64;
                (item.dst_node_id.clone(), item.raw_request.clone(), elapsed)
            });
            if let Some((dst_node, req, elapsed_ms)) = failover_job {
                if let Some(peer) = self.peers.get_mut(&dst_node)
                    && peer.active_tier != ZeroVpsTransportTier::ServerlessE2eRelay
                {
                    peer.active_tier = ZeroVpsTransportTier::ServerlessE2eRelay;
                    peer.punch_streak = 0;
                    self.failovers_to_relay = self.failovers_to_relay.saturating_add(1);
                }
                self.last_failover_ms = Some(elapsed_ms);
                let _ = self
                    .send_l3_to_peer(
                        &dst_node,
                        ZeroVpsTransportTier::ServerlessE2eRelay,
                        None,
                        &req,
                    )
                    .await;
            }
        }

        if now.saturating_duration_since(self.last_announce) >= Duration::from_secs(5) {
            self.publish_announcement().await;
        }

        let upgrade_peers: Vec<String> = self
            .peers
            .values()
            .filter(|p| {
                p.active_tier == ZeroVpsTransportTier::ServerlessE2eRelay
                    && now.saturating_duration_since(p.last_punch_sent)
                        >= self.cfg.direct_upgrade_interval
                    && (p.direct_addr.is_some()
                        || p.lan_v4.is_some()
                        || p.srflx_v4.is_some()
                        || p.global_v6.is_some())
            })
            .map(|p| p.node_id.clone())
            .collect();
        for peer_id in upgrade_peers {
            self.send_udp_punch(&peer_id).await;
        }
    }

    pub(super) fn resolve_peer(
        &self,
        target: &str,
    ) -> Option<(String, Ipv4Addr, ZeroVpsTransportTier, Option<SocketAddr>)> {
        self.peers
            .values()
            .find(|p| p.node_id == target || p.virtual_ip.to_string() == target)
            .map(|p| {
                (
                    p.node_id.clone(),
                    p.virtual_ip,
                    p.active_tier,
                    p.direct_addr,
                )
            })
    }

    pub(super) fn classify_udp_tier(&self, src: SocketAddr) -> ZeroVpsTransportTier {
        match src.ip() {
            IpAddr::V6(_) => ZeroVpsTransportTier::Ipv6Direct,
            IpAddr::V4(v4) => {
                if (v4.is_loopback() || v4.is_private())
                    && let Some(SocketAddr::V4(local)) = self.local_lan_v4
                    && (v4.is_loopback() || local.ip().octets()[..3] == v4.octets()[..3])
                {
                    return ZeroVpsTransportTier::LanUdp;
                }
                ZeroVpsTransportTier::StunP2p
            }
        }
    }
}

pub(super) fn wrap_l3_sender(sender_node_id: &str, raw_ipv4: &[u8]) -> Vec<u8> {
    let sb = sender_node_id.as_bytes();
    let slen = sb.len().min(u16::MAX as usize) as u16;
    let mut out = Vec::with_capacity(2 + usize::from(slen) + raw_ipv4.len());
    out.extend_from_slice(&slen.to_be_bytes());
    out.extend_from_slice(&sb[..usize::from(slen)]);
    out.extend_from_slice(raw_ipv4);
    out
}

pub(super) fn unwrap_l3_sender(buf: &[u8]) -> Option<(String, &[u8])> {
    if buf.len() < 2 {
        return None;
    }
    let slen = usize::from(u16::from_be_bytes([buf[0], buf[1]]));
    if buf.len() < 2 + slen {
        return None;
    }
    let sender = std::str::from_utf8(&buf[2..2 + slen]).ok()?.to_string();
    Some((sender, &buf[2 + slen..]))
}
