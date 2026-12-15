use std::fmt;
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;

use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;

use crate::addr::fill_random;

/// Hard upper bounds on AmneziaWG junk packets and handshake padding to prevent OOM DoS.
pub const MAX_AMNEZIA_JC: u16 = 128;
pub const MAX_AMNEZIA_JMAX: u16 = 1280;
pub const MAX_AMNEZIA_S_PAD: u16 = 1280;

/// AmneziaWG obfuscation parameters (junk init packets + custom H1-H4 magic headers + S1/S2 padding).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmneziaWgConfig {
    pub jc: u16,
    pub jmin: u16,
    pub jmax: u16,
    pub s1: u16,
    pub s2: u16,
    pub h1: u32,
    pub h2: u32,
    pub h3: u32,
    pub h4: u32,
}

impl AmneziaWgConfig {
    pub fn sample_obfuscation() -> Self {
        Self {
            jc: 3,
            jmin: 32,
            jmax: 64,
            s1: 12,
            s2: 16,
            h1: 0x1122_3344,
            h2: 0x2233_4455,
            h3: 0x3344_5566,
            h4: 0x4455_6677,
        }
    }

    /// Validate obfuscation bounds (`jc <= 128`, `jmin <= jmax <= 1280`, `s1/s2 <= 1280`).
    pub fn validate(&self) -> Result<(), Error> {
        if self.jc > MAX_AMNEZIA_JC {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("AmneziaWG jc {} exceeds cap {}", self.jc, MAX_AMNEZIA_JC),
            ));
        }
        if self.jmax > MAX_AMNEZIA_JMAX || self.jmin > MAX_AMNEZIA_JMAX {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "AmneziaWG jmin/jmax ({}/{}) exceeds cap {}",
                    self.jmin, self.jmax, MAX_AMNEZIA_JMAX
                ),
            ));
        }
        if self.jmin > self.jmax {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("AmneziaWG jmin {} exceeds jmax {}", self.jmin, self.jmax),
            ));
        }
        if self.s1 > MAX_AMNEZIA_S_PAD || self.s2 > MAX_AMNEZIA_S_PAD {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "AmneziaWG s1/s2 ({}/{}) exceeds cap {}",
                    self.s1, self.s2, MAX_AMNEZIA_S_PAD
                ),
            ));
        }
        Ok(())
    }

    /// Generate `jc` random junk packets with lengths uniformly inside `[jmin, jmax]`.
    pub fn generate_junk_packets(&self) -> Result<Vec<Vec<u8>>, Error> {
        self.validate()?;
        let mut packets = Vec::with_capacity(self.jc as usize);
        let lo = self.jmin as usize;
        let hi = self.jmax as usize;
        let span = hi - lo;
        for i in 0..self.jc {
            let mut r = [0u8; 2];
            fill_random(&mut r)?;
            let offset = if span == 0 {
                0
            } else {
                u16::from_le_bytes(r) as usize % (span + 1)
            };
            let len = (lo + offset).max(4);
            let mut pkt = vec![0u8; len];
            fill_random(&mut pkt)?;
            // Ensure junk packet never accidentally matches H1..H4 magic headers
            let m = u32::from_le_bytes([pkt[0], pkt[1], pkt[2], pkt[3]]);
            if m == self.h1 || m == self.h2 || m == self.h3 || m == self.h4 {
                pkt[0] ^= 0xFF ^ (i as u8);
            }
            packets.push(pkt);
        }
        Ok(packets)
    }

    /// Rewrite WireGuard message type (1..=4) to custom `h1..=h4` and prepend `s1`/`s2` junk on handshakes.
    pub fn obfuscate_outbound(&self, wg_packet: &[u8]) -> Result<Vec<u8>, Error> {
        self.validate()?;
        if wg_packet.len() < 4 {
            return Ok(wg_packet.to_vec());
        }
        let msg_type = u32::from_le_bytes([wg_packet[0], wg_packet[1], wg_packet[2], wg_packet[3]]);
        let (magic, prefix_len) = match msg_type {
            1 => (self.h1, self.s1 as usize),
            2 => (self.h2, self.s2 as usize),
            3 => (self.h3, 0usize),
            4 => (self.h4, 0usize),
            _ => return Ok(wg_packet.to_vec()),
        };
        let mut out = vec![0u8; prefix_len + wg_packet.len()];
        if prefix_len > 0 {
            fill_random(&mut out[..prefix_len])?;
        }
        out[prefix_len..prefix_len + 4].copy_from_slice(&magic.to_le_bytes());
        out[prefix_len + 4..].copy_from_slice(&wg_packet[4..]);
        Ok(out)
    }

    /// Strip `s1`/`s2` padding and restore custom `h1..=h4` magic headers back to standard WireGuard `1..=4`.
    /// Returns `None` if the packet is a junk packet to be discarded.
    pub fn deobfuscate_inbound(&self, wire: &[u8]) -> Option<Vec<u8>> {
        // Check handshake init (s1 prefix + h1)
        let s1 = self.s1 as usize;
        if wire.len() >= s1 + 4
            && u32::from_le_bytes([wire[s1], wire[s1 + 1], wire[s1 + 2], wire[s1 + 3]]) == self.h1
        {
            let mut out = wire[s1..].to_vec();
            out[0..4].copy_from_slice(&1u32.to_le_bytes());
            return Some(out);
        }
        // Check handshake response (s2 prefix + h2)
        let s2 = self.s2 as usize;
        if wire.len() >= s2 + 4
            && u32::from_le_bytes([wire[s2], wire[s2 + 1], wire[s2 + 2], wire[s2 + 3]]) == self.h2
        {
            let mut out = wire[s2..].to_vec();
            out[0..4].copy_from_slice(&2u32.to_le_bytes());
            return Some(out);
        }
        if wire.len() >= 4 {
            let magic = u32::from_le_bytes([wire[0], wire[1], wire[2], wire[3]]);
            if magic == self.h3 {
                let mut out = wire.to_vec();
                out[0..4].copy_from_slice(&3u32.to_le_bytes());
                return Some(out);
            }
            if magic == self.h4 {
                let mut out = wire.to_vec();
                out[0..4].copy_from_slice(&4u32.to_le_bytes());
                return Some(out);
            }
        }
        None
    }
}

/// Generate a fresh X25519 `(private_key, public_key)` keypair for WireGuard / AmneziaWG.
pub fn generate_wg_keypair() -> Result<([u8; 32], [u8; 32]), Error> {
    let mut raw = [0u8; 32];
    fill_random(&mut raw)?;
    let secret = StaticSecret::from(raw);
    let public = PublicKey::from(&secret);
    Ok((secret.to_bytes(), public.to_bytes()))
}

/// Real WireGuard / AmneziaWG L3 tunnel backed by `boringtun::noise::Tunn` (Noise_IKpsk2).
pub struct WireGuardPeer {
    tunn: Tunn,
    amnezia: Option<AmneziaWgConfig>,
    socket: Arc<UdpSocket>,
    peer_addr: SocketAddr,
}

impl fmt::Debug for WireGuardPeer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WireGuardPeer")
            .field("peer_addr", &self.peer_addr)
            .field("amnezia", &self.amnezia.is_some())
            .finish_non_exhaustive()
    }
}

impl WireGuardPeer {
    pub async fn bind(
        bind_addr: SocketAddr,
        peer_addr: SocketAddr,
        local_private: [u8; 32],
        peer_public: [u8; 32],
        preshared_key: Option<[u8; 32]>,
        amnezia: Option<AmneziaWgConfig>,
    ) -> Result<Self, Error> {
        if let Some(ref awg) = amnezia {
            awg.validate()?;
        }
        let socket = Arc::new(UdpSocket::bind(bind_addr).await?);
        let tunn = Tunn::new(
            StaticSecret::from(local_private),
            PublicKey::from(peer_public),
            preshared_key,
            None,
            1,
            None,
        );
        Ok(Self {
            tunn,
            amnezia,
            socket,
            peer_addr,
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr, Error> {
        self.socket.local_addr()
    }

    pub fn set_peer_addr(&mut self, addr: SocketAddr) {
        self.peer_addr = addr;
    }

    /// Initiate WireGuard Noise_IKpsk2 handshake (sending AmneziaWG junk packets first if enabled).
    pub async fn initiate_handshake(&mut self) -> Result<usize, Error> {
        let mut sent_junk = 0usize;
        if let Some(ref awg) = self.amnezia {
            for junk in awg.generate_junk_packets()? {
                self.socket.send_to(&junk, self.peer_addr).await?;
                sent_junk += 1;
            }
        }
        let mut dst = vec![0u8; 2048];
        if let TunnResult::WriteToNetwork(init_pkt) =
            self.tunn.format_handshake_initiation(&mut dst, false)
        {
            self.send_wire(init_pkt).await?;
        }
        Ok(sent_junk)
    }

    /// Encrypt and transmit a raw L3 IPv4/IPv6 packet to the peer.
    pub async fn send_ip_packet(&mut self, ip_packet: &[u8]) -> Result<(), Error> {
        let mut dst = vec![0u8; ip_packet.len() + 256];
        match self.tunn.encapsulate(ip_packet, &mut dst) {
            TunnResult::WriteToNetwork(wire) => self.send_wire(wire).await,
            TunnResult::Err(e) => Err(Error::other(format!("WG encapsulate error: {e:?}"))),
            _ => Ok(()),
        }
    }

    /// Receive one UDP datagram, process handshake or decrypt L3 IP packet.
    /// Returns `Ok(Some(plaintext_ip_packet))` when an L3 IP packet is decrypted,
    /// or `Ok(None)` when a control/handshake/junk packet was handled.
    pub async fn step_receive(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let mut raw = vec![0u8; 4096];
        let (n, src) = self.socket.recv_from(&mut raw).await?;
        let wg_bytes = if let Some(ref awg) = self.amnezia {
            let Some(restored) = awg.deobfuscate_inbound(&raw[..n]) else {
                return Ok(None); // Junk packet discarded cleanly without updating peer_addr
            };
            restored
        } else {
            raw[..n].to_vec()
        };

        let mut dst = vec![0u8; 4096];
        match self.tunn.decapsulate(None, &wg_bytes, &mut dst) {
            TunnResult::WriteToNetwork(reply) => {
                // Only update roaming peer_addr after cryptographic verification succeeds
                self.peer_addr = src;
                let first = reply.to_vec();
                self.send_wire(&first).await?;
                // Drain any queued packets ready right after handshake completes
                loop {
                    let mut flush_dst = vec![0u8; 4096];
                    match self.tunn.decapsulate(None, &[], &mut flush_dst) {
                        TunnResult::WriteToNetwork(next) => {
                            let owned = next.to_vec();
                            self.send_wire(&owned).await?;
                        }
                        _ => break,
                    }
                }
                Ok(None)
            }
            TunnResult::WriteToTunnelV4(ip, _) | TunnResult::WriteToTunnelV6(ip, _) => {
                self.peer_addr = src;
                Ok(Some(ip.to_vec()))
            }
            TunnResult::Done => {
                self.peer_addr = src;
                Ok(None)
            }
            TunnResult::Err(e) => Err(Error::new(
                ErrorKind::InvalidData,
                format!("WG decapsulate error: {e:?}"),
            )),
        }
    }

    async fn send_wire(&self, wg_pkt: &[u8]) -> Result<(), Error> {
        if let Some(ref awg) = self.amnezia {
            let obf = awg.obfuscate_outbound(wg_pkt)?;
            self.socket.send_to(&obf, self.peer_addr).await?;
        } else {
            self.socket.send_to(wg_pkt, self.peer_addr).await?;
        }
        Ok(())
    }
}

/// Build a valid minimal IPv4 UDP packet with proper IPv4 header checksum for L3 WireGuard tests.
pub fn build_test_ipv4_packet(src: [u8; 4], dst: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let total_len = (20 + 8 + payload.len()) as u16;
    let mut pkt = Vec::with_capacity(total_len as usize);
    pkt.push(0x45); // Version 4, IHL 5
    pkt.push(0x00);
    pkt.extend_from_slice(&total_len.to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]); // ID + Flags/Frag
    pkt.push(64); // TTL
    pkt.push(17); // UDP
    pkt.extend_from_slice(&[0x00, 0x00]); // Checksum placeholder
    pkt.extend_from_slice(&src);
    pkt.extend_from_slice(&dst);
    // Compute IPv4 header checksum
    let mut sum = 0u32;
    for chunk in pkt[..20].chunks_exact(2) {
        sum += u32::from(u16::from_be_bytes([chunk[0], chunk[1]]));
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    let cksum = !(sum as u16);
    pkt[10..12].copy_from_slice(&cksum.to_be_bytes());
    // UDP header
    let udp_len = (8 + payload.len()) as u16;
    pkt.extend_from_slice(&51820u16.to_be_bytes());
    pkt.extend_from_slice(&51820u16.to_be_bytes());
    pkt.extend_from_slice(&udp_len.to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x00]);
    pkt.extend_from_slice(payload);
    pkt
}
