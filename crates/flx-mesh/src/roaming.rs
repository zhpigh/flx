//! Anti-ISP UDP QoS throttle monitoring, debounced link-switch events (`emo`),
//! and real Disco direct reachability probing.

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::nat::{DiscoFrame, STUN_BINDING_REQUEST, STUN_BINDING_SUCCESS, StunPacket};

/// ISP UDP QoS throttle detector (monitors UDP loss ratio & throughput floor).
#[derive(Debug, Clone)]
pub struct UdpQosMonitor {
    pub max_loss_ratio: f64,
    pub min_throughput_kbps: u32,
    sent: u64,
    lost: u64,
    last_kbps: u32,
}

impl Default for UdpQosMonitor {
    fn default() -> Self {
        Self {
            max_loss_ratio: 0.20,
            min_throughput_kbps: 256,
            sent: 0,
            lost: 0,
            last_kbps: 10_000,
        }
    }
}

impl UdpQosMonitor {
    pub fn record_sample(&mut self, delivered: bool, measured_kbps: Option<u32>) {
        self.sent = self.sent.saturating_add(1);
        if !delivered {
            self.lost = self.lost.saturating_add(1);
        }
        if let Some(kbps) = measured_kbps {
            self.last_kbps = kbps;
        }
    }

    pub fn loss_ratio(&self) -> f64 {
        if self.sent == 0 {
            0.0
        } else {
            self.lost as f64 / self.sent as f64
        }
    }

    /// True if ISP UDP QoS throttling / packet loss requires seamless switch to TCP/TLS/443 relay.
    pub fn should_switch_to_tcp_relay(&self) -> bool {
        (self.sent >= 3 && self.loss_ratio() > self.max_loss_ratio)
            || self.last_kbps < self.min_throughput_kbps
    }

    pub fn reset(&mut self) {
        self.sent = 0;
        self.lost = 0;
        self.last_kbps = 10_000;
    }
}

/// Debounced link-switch event preventing false SSE/WebSocket drops during Wi-Fi RSSI flicker
/// or transient Wi-Fi<->5G roaming (`emo` requirement).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkSwitchEvent {
    Steady {
        active_interface: String,
    },
    SuppressedFlicker {
        active_interface: String,
        candidate: String,
    },
    ConfirmedSwitch {
        from: String,
        to: String,
    },
}

#[derive(Debug, Clone)]
pub struct LinkSwitchDebouncer {
    active_interface: String,
    pending_candidate: Option<(String, Instant)>,
    debounce_window: Duration,
    suppressed_flickers: u64,
    confirmed_switches: u64,
}

impl LinkSwitchDebouncer {
    pub fn new(initial_interface: impl Into<String>, debounce_window: Duration) -> Self {
        Self {
            active_interface: initial_interface.into(),
            pending_candidate: None,
            debounce_window,
            suppressed_flickers: 0,
            confirmed_switches: 0,
        }
    }

    /// Observe an OS interface/RSSI sample at instant `now`.
    /// Only emits `ConfirmedSwitch` after `candidate` remains stable for `debounce_window`.
    pub fn observe(&mut self, interface: &str, now: Instant) -> LinkSwitchEvent {
        if interface == self.active_interface {
            if let Some((cand, _)) = self.pending_candidate.take() {
                self.suppressed_flickers += 1;
                return LinkSwitchEvent::SuppressedFlicker {
                    active_interface: self.active_interface.clone(),
                    candidate: cand,
                };
            }
            return LinkSwitchEvent::Steady {
                active_interface: self.active_interface.clone(),
            };
        }

        match &self.pending_candidate {
            Some((cand, since)) if cand == interface => {
                if now.saturating_duration_since(*since) >= self.debounce_window {
                    let from = std::mem::replace(&mut self.active_interface, interface.to_string());
                    self.pending_candidate = None;
                    self.confirmed_switches += 1;
                    LinkSwitchEvent::ConfirmedSwitch {
                        from,
                        to: self.active_interface.clone(),
                    }
                } else {
                    LinkSwitchEvent::SuppressedFlicker {
                        active_interface: self.active_interface.clone(),
                        candidate: cand.clone(),
                    }
                }
            }
            _ => {
                self.pending_candidate = Some((interface.to_string(), now));
                self.suppressed_flickers += 1;
                LinkSwitchEvent::SuppressedFlicker {
                    active_interface: self.active_interface.clone(),
                    candidate: interface.to_string(),
                }
            }
        }
    }

    pub fn active_interface(&self) -> &str {
        &self.active_interface
    }

    pub fn suppressed_flickers(&self) -> u64 {
        self.suppressed_flickers
    }

    pub fn confirmed_switches(&self) -> u64 {
        self.confirmed_switches
    }
}

/// Real Disco UDP direct reachability probe: sends `DiscoPing` and requires verified `DiscoPong`.
pub async fn probe_direct_disco(
    sock: &UdpSocket,
    peer_udp: SocketAddr,
    sender_tag: [u8; 8],
    wait: Duration,
) -> Result<u32, Error> {
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
    let ping = DiscoFrame::Ping { nonce, sender_tag }.encode();
    let started = Instant::now();
    sock.send_to(&ping, peer_udp).await?;
    let mut buf = [0u8; 256];
    let (n, _) = timeout(wait, sock.recv_from(&mut buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "Disco direct ping timed out"))??;
    match DiscoFrame::decode(&buf[..n])? {
        DiscoFrame::Pong {
            nonce: reply_nonce, ..
        } if reply_nonce == nonce => Ok(started.elapsed().as_millis() as u32),
        _ => Err(Error::new(
            ErrorKind::InvalidData,
            "unexpected Disco reply frame",
        )),
    }
}

/// Real local RFC 5389 UDP STUN Binding responder bound to loopback for E2E NAT traversal tests.
#[derive(Debug)]
pub struct LocalStunServer {
    pub listen_addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl LocalStunServer {
    pub async fn start_loopback() -> Result<Self, Error> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        let listen_addr = sock.local_addr()?;
        let task = flx_core::spawn_boxed(async move {
            let mut buf = [0u8; 1500];
            while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
                if let Ok(req) = StunPacket::decode(&buf[..n])
                    && req.msg_type == STUN_BINDING_REQUEST
                {
                    let resp = StunPacket::binding_success(req.transaction_id, peer).encode();
                    let _ = sock.send_to(&resp, peer).await;
                }
            }
        });
        Ok(Self { listen_addr, task })
    }

    pub fn shutdown(self) {
        self.task.abort();
    }
}

impl Drop for LocalStunServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Send a real RFC 5389 STUN Binding Request over `sock` and return the observed reflexive `SocketAddr`.
pub async fn probe_stun_reflexive_addr(
    sock: &UdpSocket,
    stun_server: SocketAddr,
    wait: Duration,
) -> Result<SocketAddr, Error> {
    let mut tx_id = [0u8; 12];
    getrandom::fill(&mut tx_id).map_err(|_| Error::other("csprng failure"))?;
    let req = StunPacket::binding_request(tx_id).encode();
    sock.send_to(&req, stun_server).await?;
    let mut buf = [0u8; 1500];
    let (n, _) = timeout(wait, sock.recv_from(&mut buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "STUN probe timed out"))??;
    let resp = StunPacket::decode(&buf[..n])?;
    if resp.msg_type != STUN_BINDING_SUCCESS || resp.transaction_id != tx_id {
        return Err(Error::new(ErrorKind::InvalidData, "mismatched STUN reply"));
    }
    resp.xor_mapped_addr.ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidData,
            "STUN reply missing XOR-MAPPED-ADDRESS",
        )
    })
}
