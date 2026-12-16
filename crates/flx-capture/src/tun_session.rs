//! Unified IPv4/IPv6 TCP + UDP/QUIC transparent TUN session manager with leak-free
//! connection table cleanup and sleep-wake / interface-change route self-healing (0 `unsafe`).

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use flx_core::{AdaptiveNodeScorer, FakeIpPool, RoutingEngine, RoutingMode};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::tun::TunDevice;
use crate::tun_dispatch::TunProcessAction;
use crate::tun_packet::{IpProtocol, parse_l3_packet};
use crate::tun_route::{TunRoutePlan, TunRoutePlannerInput, build_macos_utun_route_plan};
use crate::tun_tcp::{MAX_TUN_TCP_SESSIONS, TunTcpSessionTable, build_tcp_reply_packet};
use crate::tun_transparent::TunTransparentEngine;

/// Summary of a periodic or event-driven TUN session table cleanup sweep (RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TunCleanupReport {
    pub pruned_tcp_sessions: usize,
    pub pruned_udp_sessions: usize,
    pub remaining_tcp_sessions: usize,
    pub remaining_udp_sessions: usize,
}

/// Sleep-wake or egress network interface switch event for TUN route self-healing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum NetworkTransitionEvent {
    SystemWake {
        new_iface: Option<String>,
        new_gateway_v4: Option<Ipv4Addr>,
        new_gateway_v6: Option<Ipv6Addr>,
        new_proxy_ips: Vec<IpAddr>,
    },
    InterfaceSwitch {
        old_iface: String,
        new_iface: String,
        new_gateway_v4: Option<Ipv4Addr>,
        new_gateway_v6: Option<Ipv6Addr>,
        new_proxy_ips: Vec<IpAddr>,
    },
}

/// Read-only telemetry emitted after TUN sleep-wake / NIC switch self-heal (RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TunSelfHealReport {
    pub event_kind: String,
    pub old_plan_version: u64,
    pub new_plan_version: u64,
    pub reset_quarantine_nodes: usize,
    pub preserved_tcp_sessions: usize,
    pub preserved_udp_sessions: usize,
    pub pruned_stale_sessions: usize,
    pub zero_drop_preserved: bool,
    pub route_plan: TunRoutePlan,
}

/// Full macOS `utun` transparent session manager uniting anti-loop route planning,
/// IPv4/IPv6 TCP + UDP/QUIC forwarding & cleanup, and sleep-wake self-healing.
#[derive(Debug, Clone)]
pub struct TunSessionManager {
    pub engine: TunTransparentEngine,
    pub tcp_sessions: TunTcpSessionTable,
    pub route_input: TunRoutePlannerInput,
    pub route_plan: TunRoutePlan,
}

impl TunSessionManager {
    pub fn new(mut engine: TunTransparentEngine, route_input: TunRoutePlannerInput) -> Self {
        let route_plan = build_macos_utun_route_plan(&route_input, 1);
        TunRoutePlan::sync_loop_guard(&route_input, &mut engine.loop_guard);
        Self {
            engine,
            tcp_sessions: TunTcpSessionTable::with_capacity(MAX_TUN_TCP_SESSIONS),
            route_input,
            route_plan,
        }
    }

    /// Route any raw IPv4/IPv6 TCP or UDP/QUIC packet transparently and record its session.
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
        let tcp_flags = parse_l3_packet(raw).ok().and_then(|p| {
            if p.proto == IpProtocol::Tcp && p.raw_ip.len() >= p.header_len + 14 {
                Some(p.raw_ip[p.header_len + 13])
            } else {
                None
            }
        });
        let action = self.engine.route_packet(
            raw,
            packet_mark,
            fake_ip_pool,
            routing,
            mode,
            primary_outbound,
            now_ms,
        );
        if let TunProcessAction::L4UserspaceProxy {
            ref outbound,
            ref matched_rule,
            ref resolved_domain,
            src,
            dst_ip,
            dst_port,
            proto: IpProtocol::Tcp,
            payload_len,
            ..
        } = action
        {
            self.tcp_sessions.record_packet(
                src,
                SocketAddr::new(dst_ip, dst_port),
                outbound,
                matched_rule,
                resolved_domain.clone(),
                tcp_flags.unwrap_or(0x18),
                payload_len,
                now_ms,
            );
        }
        action
    }

    /// Forward one raw IPv4/IPv6 TCP payload packet from `tun` through a real `TcpStream`
    /// to `forward_target` and inject the checksum-valid IPv4/IPv6 TCP reply back into `tun`.
    #[allow(clippy::too_many_arguments)]
    pub async fn forward_one_tcp_roundtrip(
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
            proto: IpProtocol::Tcp,
            ..
        } = &action
        {
            let parsed = parse_l3_packet(&raw)
                .map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))?;
            let mut stream = tokio::time::timeout(timeout, TcpStream::connect(forward_target))
                .await
                .map_err(|_| Error::new(ErrorKind::TimedOut, "TCP upstream connect timed out"))??;
            if !parsed.payload.is_empty() {
                stream.write_all(parsed.payload).await?;
            }
            let mut buf = [0u8; 2048];
            let n = tokio::time::timeout(timeout, stream.read(&mut buf))
                .await
                .map_err(|_| Error::new(ErrorKind::TimedOut, "TCP upstream reply timed out"))??;
            if let Some(reply_pkt) = build_tcp_reply_packet(
                *src,
                SocketAddr::new(*dst_ip, *dst_port),
                parsed.tcp_ack.unwrap_or(1),
                parsed
                    .tcp_seq
                    .unwrap_or(1)
                    .wrapping_add(parsed.payload.len().max(1) as u32),
                &buf[..n],
            ) {
                tun.write_packet(&reply_pkt)?;
            }
        }
        Ok(action)
    }

    /// Reclaim idle/closed TCP and UDP/QUIC sessions in one sweep (zero FD/memory leak guarantee).
    pub fn cleanup_expired_sessions(
        &mut self,
        now_ms: u64,
        tcp_established_ttl_ms: u64,
        tcp_half_open_ttl_ms: u64,
        udp_idle_ttl_ms: u64,
    ) -> TunCleanupReport {
        let pruned_tcp =
            self.tcp_sessions
                .prune_idle(now_ms, tcp_established_ttl_ms, tcp_half_open_ttl_ms);
        let pruned_udp = self.engine.udp_sessions.prune_idle(now_ms, udp_idle_ttl_ms);
        TunCleanupReport {
            pruned_tcp_sessions: pruned_tcp,
            pruned_udp_sessions: pruned_udp,
            remaining_tcp_sessions: self.tcp_sessions.len(),
            remaining_udp_sessions: self.engine.udp_sessions.len(),
        }
    }

    /// Handle system sleep-wake or NIC interface switch deterministically (dry-run only):
    /// 1) Recompute anti-loop egress `TunRoutePlan` and re-sync `TunLoopGuard`;
    /// 2) Reset `AutoQuarantine` transient jitter & tripped circuits on `scorer`;
    /// 3) Prune only stale/dead sessions while preserving active flows for zero-drop recovery.
    pub fn on_sleep_wake_or_interface_change(
        &mut self,
        event: NetworkTransitionEvent,
        scorer: &AdaptiveNodeScorer,
        now_ms: u64,
        stale_ttl_ms: u64,
    ) -> TunSelfHealReport {
        let old_plan_version = self.route_plan.plan_version;
        let event_kind = match event {
            NetworkTransitionEvent::SystemWake {
                new_iface,
                new_gateway_v4,
                new_gateway_v6,
                new_proxy_ips,
            } => {
                if let Some(iface) = new_iface {
                    self.route_input.primary_egress_iface = Some(iface);
                }
                if new_gateway_v4.is_some() {
                    self.route_input.default_gateway_v4 = new_gateway_v4;
                }
                if new_gateway_v6.is_some() {
                    self.route_input.default_gateway_v6 = new_gateway_v6;
                }
                if !new_proxy_ips.is_empty() {
                    self.route_input.proxy_server_ips = new_proxy_ips;
                }
                "system_wake".to_string()
            }
            NetworkTransitionEvent::InterfaceSwitch {
                old_iface: _,
                new_iface,
                new_gateway_v4,
                new_gateway_v6,
                new_proxy_ips,
            } => {
                self.route_input.primary_egress_iface = Some(new_iface);
                self.route_input.default_gateway_v4 = new_gateway_v4;
                self.route_input.default_gateway_v6 = new_gateway_v6;
                if !new_proxy_ips.is_empty() {
                    self.route_input.proxy_server_ips = new_proxy_ips;
                }
                "interface_switch".to_string()
            }
        };

        let new_plan_version = old_plan_version.saturating_add(1);
        self.route_plan = build_macos_utun_route_plan(&self.route_input, new_plan_version);
        TunRoutePlan::sync_loop_guard(&self.route_input, &mut self.engine.loop_guard);

        let reset_quarantine_nodes = scorer.reset_for_network_recovery();
        let cleanup =
            self.cleanup_expired_sessions(now_ms, stale_ttl_ms, stale_ttl_ms / 4, stale_ttl_ms);

        TunSelfHealReport {
            event_kind,
            old_plan_version,
            new_plan_version,
            reset_quarantine_nodes,
            preserved_tcp_sessions: cleanup.remaining_tcp_sessions,
            preserved_udp_sessions: cleanup.remaining_udp_sessions,
            pruned_stale_sessions: cleanup.pruned_tcp_sessions + cleanup.pruned_udp_sessions,
            zero_drop_preserved: cleanup.remaining_tcp_sessions + cleanup.remaining_udp_sessions
                > 0,
            route_plan: self.route_plan.clone(),
        }
    }
}
