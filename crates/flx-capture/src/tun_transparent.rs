//! Transparent full-traffic TUN engine with bounded UDP/QUIC NAT session tracking,
//! anti-loop protection, and truthful `TunActive` / `MixedFallback` activation (0 `unsafe`).

use std::collections::HashMap;
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::time::Duration;

use flx_core::{FakeIpPool, RoutingEngine, RoutingMode};
use serde::Serialize;
use tokio::net::UdpSocket;

use crate::tun::{TunConfig, TunDevice};
use crate::tun_dispatch::{TunPacketProcessor, TunProcessAction};
use crate::tun_os::{CaptureMode, TunCapabilityReport, TunOpenOutcome};
use crate::tun_packet::{IpProtocol, parse_l3_packet};
use crate::tun_udp::{
    TunLoopGuard, UdpTransportKind, build_udp_reply_packet, classify_udp_payload,
};

pub const MAX_TUN_UDP_SESSIONS: usize = 2_048;

/// Active transparent UDP/QUIC NAT session entry (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TunUdpSession {
    pub src: SocketAddr,
    pub dst: SocketAddr,
    pub outbound: String,
    pub matched_rule: String,
    pub transport_kind: UdpTransportKind,
    pub quic_version: Option<u32>,
    pub packets: u64,
    pub bytes: u64,
    pub last_active_ms: u64,
}

/// Bounded UDP/QUIC session table with oldest-entry eviction and idle TTL pruning.
#[derive(Debug, Clone, Default)]
pub struct TunUdpSessionTable {
    sessions: HashMap<(SocketAddr, SocketAddr), TunUdpSession>,
    max_sessions: usize,
}

impl TunUdpSessionTable {
    pub fn with_capacity(max_sessions: usize) -> Self {
        Self {
            sessions: HashMap::new(),
            max_sessions: max_sessions.clamp(16, MAX_TUN_UDP_SESSIONS),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_packet(
        &mut self,
        src: SocketAddr,
        dst: SocketAddr,
        outbound: &str,
        matched_rule: &str,
        transport_kind: UdpTransportKind,
        quic_version: Option<u32>,
        payload_len: usize,
        now_ms: u64,
    ) {
        let cap = if self.max_sessions == 0 {
            MAX_TUN_UDP_SESSIONS
        } else {
            self.max_sessions
        };
        let key = (src, dst);
        if let Some(existing) = self.sessions.get_mut(&key) {
            existing.packets = existing.packets.saturating_add(1);
            existing.bytes = existing.bytes.saturating_add(payload_len as u64);
            existing.last_active_ms = now_ms;
            if quic_version.is_some() {
                existing.quic_version = quic_version;
            }
            return;
        }
        if self.sessions.len() >= cap
            && let Some(oldest) = self
                .sessions
                .iter()
                .min_by_key(|(_, v)| v.last_active_ms)
                .map(|(k, _)| *k)
        {
            self.sessions.remove(&oldest);
        }
        self.sessions.insert(
            key,
            TunUdpSession {
                src,
                dst,
                outbound: outbound.to_string(),
                matched_rule: matched_rule.to_string(),
                transport_kind,
                quic_version,
                packets: 1,
                bytes: payload_len as u64,
                last_active_ms: now_ms,
            },
        );
    }

    pub fn prune_idle(&mut self, now_ms: u64, idle_ttl_ms: u64) -> usize {
        let before = self.sessions.len();
        self.sessions
            .retain(|_, v| now_ms.saturating_sub(v.last_active_ms) <= idle_ttl_ms);
        before - self.sessions.len()
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn get(&self, src: SocketAddr, dst: SocketAddr) -> Option<&TunUdpSession> {
        self.sessions.get(&(src, dst))
    }
}

/// Transparent TUN full-traffic engine combining capability check, anti-loop protection,
/// `TunPacketProcessor` (RoutingEngine + Fake-IP + KillSwitch), and UDP/QUIC session tracking.
#[derive(Debug, Clone)]
pub struct TunTransparentEngine {
    pub processor: TunPacketProcessor,
    pub loop_guard: TunLoopGuard,
    pub udp_sessions: TunUdpSessionTable,
    pub effective_mode: CaptureMode,
}

impl TunTransparentEngine {
    /// Activate native TUN if OS capability permits, otherwise deterministically degrade to `MixedFallback`.
    pub fn activate_with_capability(
        config: &TunConfig,
        capability: TunCapabilityReport,
        processor: TunPacketProcessor,
        loop_guard: TunLoopGuard,
    ) -> (Self, TunOpenOutcome) {
        let effective_mode = capability.effective_mode;
        let outcome = if effective_mode == CaptureMode::TunActive {
            TunOpenOutcome::ReadyForNativeTun {
                interface_name: config.name.clone(),
                report: capability,
            }
        } else {
            TunOpenOutcome::Fallback {
                fallback_mode: effective_mode,
                report: capability,
            }
        };
        let engine = Self {
            processor,
            loop_guard,
            udp_sessions: TunUdpSessionTable::with_capacity(MAX_TUN_UDP_SESSIONS),
            effective_mode,
        };
        (engine, outcome)
    }

    /// Inspect & route a raw IPv4/IPv6 packet through anti-loop guard, KillSwitch, Fake-IP,
    /// `RoutingEngine`, and UDP/QUIC session tracking.
    #[allow(clippy::too_many_arguments)]
    pub fn route_packet(
        &mut self,
        raw: &[u8],
        packet_mark: Option<u32>,
        fake_ip_pool: &FakeIpPool,
        routing: &RoutingEngine,
        mode: RoutingMode,
        primary_outbound: &str,
        now_ms: u64,
    ) -> TunProcessAction {
        let parsed = match parse_l3_packet(raw) {
            Ok(p) => p,
            Err(error) => return TunProcessAction::DropInvalid { error },
        };
        if let Some(reason) = self.loop_guard.check_loop(&parsed, packet_mark) {
            return TunProcessAction::LoopBypass {
                reason: reason.to_string(),
                dst_ip: parsed.dst_ip,
                dst_port: parsed.dst_port.unwrap_or(0),
            };
        }
        let action =
            self.processor
                .process_packet(raw, fake_ip_pool, routing, mode, primary_outbound);
        if let TunProcessAction::L4UserspaceProxy {
            ref outbound,
            ref matched_rule,
            src,
            dst_ip,
            dst_port,
            proto: IpProtocol::Udp,
            payload_len,
            ..
        } = action
        {
            let (kind, quic_info) = classify_udp_payload(dst_port, parsed.payload);
            self.udp_sessions.record_packet(
                src,
                SocketAddr::new(dst_ip, dst_port),
                outbound,
                matched_rule,
                kind,
                quic_info.map(|q| q.version),
                payload_len,
                now_ms,
            );
        }
        action
    }

    /// Forward a single UDP/QUIC packet from a `TunDevice` through a real `UdpSocket` to `forward_target`
    /// and write the checksum-valid IPv4/IPv6 UDP reply back into `tun`.
    #[allow(clippy::too_many_arguments)]
    pub async fn forward_one_udp_roundtrip(
        &mut self,
        tun: &mut dyn TunDevice,
        fake_ip_pool: &FakeIpPool,
        routing: &RoutingEngine,
        mode: RoutingMode,
        primary_outbound: &str,
        forward_target: SocketAddr,
        timeout: Duration,
        now_ms: u64,
    ) -> Result<TunProcessAction, Error> {
        let raw = tun
            .try_read_packet()?
            .ok_or_else(|| Error::new(ErrorKind::WouldBlock, "no packet available in TUN"))?;
        let action = self.route_packet(
            &raw,
            None,
            fake_ip_pool,
            routing,
            mode,
            primary_outbound,
            now_ms,
        );
        if let TunProcessAction::L4UserspaceProxy {
            src,
            dst_ip,
            dst_port,
            proto: IpProtocol::Udp,
            ..
        } = &action
        {
            let parsed = parse_l3_packet(&raw)
                .map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))?;
            let bind_addr: SocketAddr = if forward_target.is_ipv6() {
                "[::1]:0".parse().expect("valid ipv6 loopback")
            } else {
                "127.0.0.1:0".parse().expect("valid ipv4 loopback")
            };
            let sock = UdpSocket::bind(bind_addr).await?;
            sock.send_to(parsed.payload, forward_target).await?;
            let mut buf = [0u8; 2048];
            let (n, _) = tokio::time::timeout(timeout, sock.recv_from(&mut buf))
                .await
                .map_err(|_| Error::new(ErrorKind::TimedOut, "UDP upstream reply timed out"))??;
            if let Some(reply_pkt) =
                build_udp_reply_packet(*src, SocketAddr::new(*dst_ip, *dst_port), &buf[..n])
            {
                tun.write_packet(&reply_pkt)?;
            }
        }
        Ok(action)
    }
}
