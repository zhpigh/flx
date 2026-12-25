//! User-space Subnet Router SNAT + ICMP Echo forwarding table and non-root forwarders
//! (`OsUnprivilegedIcmpForwarder` + real socket `UdpLanIcmpForwarder`, 0 `unsafe`).

use std::fmt;
use std::future::Future;
use std::io::{Error, ErrorKind};
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::time::{Duration, Instant};

use flx_core::VecMap;
use tokio::net::UdpSocket;
use tokio::process::Command;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::packet::{
    ICMP_ECHO_REPLY, build_echo_reply_for_request, build_ipv4_icmp_echo, parse_ipv4_icmp_echo,
    rewrite_ipv4_icmp_nat,
};

/// Maximum concurrent SNAT entries retained in `IcmpSnatTable` (anti-OOM bound).
pub const MAX_ICMP_NAT_ENTRIES: usize = 1_024;
/// Default idle TTL for ICMP SNAT mappings.
pub const DEFAULT_ICMP_NAT_TTL: Duration = Duration::from_secs(30);

/// Original client tuple uniquely identifying an ICMP Echo Request before SNAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IcmpNatKey {
    pub orig_src_ip: Ipv4Addr,
    pub orig_id: u16,
    pub orig_seq: u16,
}

/// Active bidirectional ICMP SNAT mapping entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IcmpNatEntry {
    pub orig_src_ip: Ipv4Addr,
    pub orig_dst_ip: Ipv4Addr,
    pub orig_id: u16,
    pub orig_seq: u16,
    pub local_echo_id: u16,
    pub created_at: Instant,
    pub last_seen: Instant,
}

/// Bounded user-space ICMP SNAT table mapping `(orig_src_ip, icmp_id, seq) <-> local_echo_id`
/// so physical LAN targets reply directly to the exit node without static router routes.
#[derive(Debug, Clone)]
pub struct IcmpSnatTable {
    by_local_id: VecMap<u16, IcmpNatEntry>,
    by_orig_key: VecMap<IcmpNatKey, u16>,
    next_local_id: u16,
    max_entries: usize,
    ttl: Duration,
}

impl Default for IcmpSnatTable {
    fn default() -> Self {
        Self::new(MAX_ICMP_NAT_ENTRIES, DEFAULT_ICMP_NAT_TTL)
    }
}

impl IcmpSnatTable {
    pub fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            by_local_id: VecMap::new(),
            by_orig_key: VecMap::new(),
            next_local_id: 0x4000,
            max_entries: max_entries.clamp(16, MAX_ICMP_NAT_ENTRIES),
            ttl,
        }
    }

    pub fn len(&self) -> usize {
        self.by_local_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_local_id.is_empty()
    }

    /// Reclaim expired SNAT entries older than `self.ttl`.
    pub fn prune_expired(&mut self, now: Instant) -> usize {
        let ttl = self.ttl;
        let expired: Vec<(u16, IcmpNatKey)> = self
            .by_local_id
            .iter()
            .filter(|(_, e)| now.saturating_duration_since(e.last_seen) > ttl)
            .map(|(lid, e)| {
                (
                    *lid,
                    IcmpNatKey {
                        orig_src_ip: e.orig_src_ip,
                        orig_id: e.orig_id,
                        orig_seq: e.orig_seq,
                    },
                )
            })
            .collect();
        for (lid, key) in &expired {
            self.by_local_id.remove(lid);
            self.by_orig_key.remove(key);
        }
        expired.len()
    }

    /// Allocate or reuse a `local_echo_id` for `(orig_src_ip, orig_id, orig_seq)`.
    pub fn allocate_snat(
        &mut self,
        orig_src_ip: Ipv4Addr,
        orig_dst_ip: Ipv4Addr,
        orig_id: u16,
        orig_seq: u16,
        now: Instant,
    ) -> u16 {
        self.prune_expired(now);
        let key = IcmpNatKey {
            orig_src_ip,
            orig_id,
            orig_seq,
        };
        if let Some(&existing_id) = self.by_orig_key.get(&key)
            && let Some(entry) = self.by_local_id.get_mut(&existing_id)
            && entry.orig_dst_ip == orig_dst_ip
        {
            entry.last_seen = now;
            return existing_id;
        }
        if self.by_local_id.len() >= self.max_entries
            && let Some((oldest_lid, oldest_key)) = self
                .by_local_id
                .iter()
                .min_by_key(|(_, e)| e.last_seen)
                .map(|(lid, e)| {
                    (
                        *lid,
                        IcmpNatKey {
                            orig_src_ip: e.orig_src_ip,
                            orig_id: e.orig_id,
                            orig_seq: e.orig_seq,
                        },
                    )
                })
        {
            self.by_local_id.remove(&oldest_lid);
            self.by_orig_key.remove(&oldest_key);
        }

        let mut candidate = self.next_local_id;
        for _ in 0..u16::MAX {
            let id = if candidate == 0 { 1 } else { candidate };
            candidate = id.wrapping_add(1);
            if !self.by_local_id.contains_key(&id) {
                self.next_local_id = candidate;
                let entry = IcmpNatEntry {
                    orig_src_ip,
                    orig_dst_ip,
                    orig_id,
                    orig_seq,
                    local_echo_id: id,
                    created_at: now,
                    last_seen: now,
                };
                self.by_local_id.insert(id, entry);
                self.by_orig_key.insert(key, id);
                return id;
            }
        }
        1
    }

    /// Translate an incoming Mesh ICMP Echo Request to egress via `exit_lan_ip` (SNAT).
    /// Returns `(local_echo_id, snat_ipv4_packet)` with recomputed IPv4 & ICMP checksums.
    pub fn snat_outbound_request(
        &mut self,
        raw_req: &[u8],
        exit_lan_ip: Ipv4Addr,
        now: Instant,
    ) -> Option<(u16, Vec<u8>)> {
        let view = parse_ipv4_icmp_echo(raw_req).ok()?;
        if !view.is_request() || !view.checksums_valid() {
            return None;
        }
        let local_id = self.allocate_snat(
            view.src_ip,
            view.dst_ip,
            view.identifier,
            view.sequence,
            now,
        );
        let snat_pkt =
            rewrite_ipv4_icmp_nat(raw_req, Some(exit_lan_ip), None, Some(local_id), true)?;
        Some((local_id, snat_pkt))
    }

    /// Reverse-NAT a LAN ICMP Echo Reply back to the originating Mesh peer virtual IP and ICMP ID.
    pub fn reverse_nat_inbound_reply(&mut self, raw_reply: &[u8], now: Instant) -> Option<Vec<u8>> {
        let view = parse_ipv4_icmp_echo(raw_reply).ok()?;
        if !view.is_reply() || !view.checksums_valid() {
            return None;
        }
        let entry = self.by_local_id.get_mut(&view.identifier)?;
        if entry.orig_dst_ip != view.src_ip || entry.orig_seq != view.sequence {
            return None;
        }
        entry.last_seen = now;
        let orig_src = entry.orig_src_ip;
        let orig_id = entry.orig_id;
        rewrite_ipv4_icmp_nat(raw_reply, None, Some(orig_src), Some(orig_id), true)
    }
}

/// Async pluggable ICMP Echo forwarder used by Subnet Router exit nodes (pure safe Rust).
pub trait IcmpEchoForwarder: Send + Sync + fmt::Debug {
    fn forward_echo<'a>(
        &'a self,
        snat_request_ip: &'a [u8],
        target_ip: Ipv4Addr,
        wait: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send + 'a>>;
}

/// Non-root OS ICMP Echo forwarder using standard unprivileged platform ping utilities
/// (`SOCK_DGRAM / IPPROTO_ICMP` on macOS/Linux/Android, `IcmpSendEcho` on Windows; 0 `unsafe`).
#[derive(Debug, Default, Clone)]
pub struct OsUnprivilegedIcmpForwarder;

impl IcmpEchoForwarder for OsUnprivilegedIcmpForwarder {
    fn forward_echo<'a>(
        &'a self,
        snat_request_ip: &'a [u8],
        target_ip: Ipv4Addr,
        wait: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send + 'a>> {
        Box::pin(async move {
            let parsed = parse_ipv4_icmp_echo(snat_request_ip)
                .map_err(|e| Error::new(ErrorKind::InvalidInput, e))?;
            let secs = wait.as_secs().clamp(1, 5).to_string();
            let ms = wait.as_millis().clamp(250, 5000).to_string();
            let target = target_ip.to_string();

            let mut cmd = if cfg!(target_os = "macos") {
                let mut c = Command::new("/sbin/ping");
                c.args(["-c", "1", "-t", &secs, &target]);
                c
            } else if cfg!(target_os = "windows") {
                let mut c = Command::new("ping.exe");
                c.args(["-n", "1", "-w", &ms, &target]);
                c
            } else {
                let mut c = Command::new("ping");
                c.args(["-c", "1", "-W", &secs, &target]);
                c
            };

            let out = timeout(wait + Duration::from_millis(500), cmd.output())
                .await
                .map_err(|_| Error::new(ErrorKind::TimedOut, "OS ICMP probe timed out"))??;
            if !out.status.success() {
                return Err(Error::new(
                    ErrorKind::HostUnreachable,
                    format!("LAN host {target_ip} did not answer ICMP Echo"),
                ));
            }
            Ok(build_ipv4_icmp_echo(
                target_ip,
                parsed.src_ip,
                ICMP_ECHO_REPLY,
                parsed.identifier,
                parsed.sequence,
                64,
                &parsed.payload,
            ))
        })
    }
}

/// Real async UDP-backed LAN ICMP forwarder forwarding raw SNATed IPv4/ICMP packets over
/// a real socket to a LAN responder (used for deterministic zero-mock Subnet Router E2E tests).
#[derive(Debug, Clone)]
pub struct UdpLanIcmpForwarder {
    lan_responder_addr: SocketAddr,
}

impl UdpLanIcmpForwarder {
    pub const fn new(lan_responder_addr: SocketAddr) -> Self {
        Self { lan_responder_addr }
    }
}

impl IcmpEchoForwarder for UdpLanIcmpForwarder {
    fn forward_echo<'a>(
        &'a self,
        snat_request_ip: &'a [u8],
        _target_ip: Ipv4Addr,
        wait: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send + 'a>> {
        Box::pin(async move {
            let sock = UdpSocket::bind("127.0.0.1:0").await?;
            sock.send_to(snat_request_ip, self.lan_responder_addr)
                .await?;
            let mut buf = [0u8; 2048];
            let (n, _) = timeout(wait, sock.recv_from(&mut buf))
                .await
                .map_err(|_| Error::new(ErrorKind::TimedOut, "LAN ICMP reply timed out"))??;
            Ok(buf[..n].to_vec())
        })
    }
}

/// Real async loopback LAN host ICMP responder (knows ONLY its own LAN IP & exit node's
/// LAN IP — has NO `flx` installed and NO route to `100.64.0.0/10`!).
#[derive(Debug)]
pub struct LanHostIcmpResponder {
    pub listen_addr: SocketAddr,
    pub host_lan_ip: Ipv4Addr,
    pub allowed_lan_src: Ipv4Addr,
    task: JoinHandle<()>,
}

impl LanHostIcmpResponder {
    /// Start a live LAN host that ONLY answers ICMP Echo Requests arriving from `allowed_lan_src`
    /// (proving SNAT happened!) destined to `host_lan_ip`.
    pub async fn start_loopback(
        host_lan_ip: Ipv4Addr,
        allowed_lan_src: Ipv4Addr,
    ) -> Result<Self, Error> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        let listen_addr = sock.local_addr()?;
        let task = flx_core::spawn_boxed(async move {
            let mut buf = [0u8; 2048];
            while let Ok((n, from)) = sock.recv_from(&mut buf).await {
                let raw = &buf[..n];
                let Ok(parsed) = parse_ipv4_icmp_echo(raw) else {
                    continue;
                };
                // Enforce realistic LAN routing: host has NO route to 100.64/10, only replies
                // when src matches the exit node's physical LAN IP (`allowed_lan_src`)!
                if parsed.is_request()
                    && parsed.checksums_valid()
                    && parsed.dst_ip == host_lan_ip
                    && parsed.src_ip == allowed_lan_src
                    && let Some(reply) = build_echo_reply_for_request(raw, 64)
                {
                    let _ = sock.send_to(&reply, from).await;
                }
            }
        });
        Ok(Self {
            listen_addr,
            host_lan_ip,
            allowed_lan_src,
            task,
        })
    }
}

impl Drop for LanHostIcmpResponder {
    fn drop(&mut self) {
        self.task.abort();
    }
}
