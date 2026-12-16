//! Hysteria2 QUIC Datagram UDP packet codec and bounded-LRU fragment reassembler.

use flx_core::VecMap;
use std::collections::HashMap;
use std::io::{Error, ErrorKind};

use crate::addr::{decode_quic_varint_slice, encode_quic_varint};
use crate::hysteria2::{HY2_MAX_ADDR_LEN, HY2_MAX_PENDING_FRAGMENTS};

/// Hysteria2 QUIC Datagram UDP frame (`session_id | packet_id | frag_id | frag_count | addr | payload`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hysteria2UdpPacket {
    pub session_id: u32,
    pub packet_id: u16,
    pub frag_id: u8,
    pub frag_count: u8,
    pub addr: String,
    pub payload: Vec<u8>,
}

impl Hysteria2UdpPacket {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(16 + self.addr.len() + self.payload.len());
        out.extend_from_slice(&self.session_id.to_be_bytes());
        out.extend_from_slice(&self.packet_id.to_be_bytes());
        out.push(self.frag_id);
        out.push(self.frag_count);
        encode_quic_varint(self.addr.len() as u64, &mut out)?;
        out.extend_from_slice(self.addr.as_bytes());
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < 9 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated Hy2 UDP packet",
            ));
        }
        let session_id = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let packet_id = u16::from_be_bytes([buf[4], buf[5]]);
        let frag_id = buf[6];
        let frag_count = buf[7];
        let (addr_len, consumed) = decode_quic_varint_slice(&buf[8..])?;
        if addr_len > HY2_MAX_ADDR_LEN as u64 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "Hy2 UDP addr_len exceeds maximum",
            ));
        }
        let addr_start = 8 + consumed;
        let addr_end = addr_start
            .checked_add(addr_len as usize)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "Hy2 UDP addr_len overflow"))?;
        if buf.len() < addr_end {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated Hy2 UDP addr",
            ));
        }
        let addr = String::from_utf8(buf[addr_start..addr_end].to_vec())
            .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid utf-8 Hy2 UDP addr"))?;
        Ok(Self {
            session_id,
            packet_id,
            frag_id,
            frag_count,
            addr,
            payload: buf[addr_end..].to_vec(),
        })
    }
}

#[derive(Debug)]
struct PendingFragments {
    addr: String,
    parts: Vec<Option<Vec<u8>>>,
    order_tick: u64,
}

/// Reassembles fragmented Hysteria2 QUIC Datagram UDP payloads with strict bounded memory.
/// Maintains exact 1:1 `pending` <-> `order` symmetry on completion and eviction (P2-1).
#[derive(Debug, Default)]
pub struct UdpFragmentReassembler {
    pending: HashMap<(u32, u16), PendingFragments>,
    order: VecMap<u64, (u32, u16)>,
    next_tick: u64,
}

impl UdpFragmentReassembler {
    /// Push a fragment; returns `Some((addr, full_payload))` once all fragments arrive.
    pub fn push(&mut self, pkt: Hysteria2UdpPacket) -> Option<(String, Vec<u8>)> {
        if pkt.frag_count <= 1 {
            return Some((pkt.addr, pkt.payload));
        }
        if pkt.frag_count > 64 || pkt.frag_id >= pkt.frag_count {
            return None;
        }
        let key = (pkt.session_id, pkt.packet_id);
        if !self.pending.contains_key(&key) {
            while self.pending.len() >= HY2_MAX_PENDING_FRAGMENTS {
                if let Some((_, oldest_key)) = self.order.pop_first() {
                    self.pending.remove(&oldest_key);
                } else {
                    break;
                }
            }
            self.next_tick = self.next_tick.saturating_add(1);
            let tick = self.next_tick;
            self.order.insert(tick, key);
            self.pending.insert(
                key,
                PendingFragments {
                    addr: pkt.addr.clone(),
                    parts: vec![None; pkt.frag_count as usize],
                    order_tick: tick,
                },
            );
        }
        let entry = self.pending.get_mut(&key)?;
        let idx = pkt.frag_id as usize;
        if idx < entry.parts.len() {
            entry.parts[idx] = Some(pkt.payload);
        }
        if entry.parts.iter().all(Option::is_some) {
            let completed = self.pending.remove(&key)?;
            self.order.remove(&completed.order_tick);
            let mut merged = Vec::new();
            for part in completed.parts.into_iter().flatten() {
                merged.extend_from_slice(&part);
            }
            return Some((completed.addr, merged));
        }
        None
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub fn order_len(&self) -> usize {
        self.order.len()
    }
}
