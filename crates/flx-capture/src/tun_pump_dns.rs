//! Pure-safe Fake-IP DNS responder helpers for `TunPacketPipeline` (0 `unsafe`).

use std::net::Ipv4Addr;

use flx_core::FakeIpPool;

/// Synthesize a minimal RFC 1035 A-record DNS reply allocating from `fake_ip_pool`.
pub(crate) fn synthesize_fake_ip_dns_reply(
    fake_ip_pool: &mut FakeIpPool,
    query: &[u8],
) -> Option<Vec<u8>> {
    if query.len() < 17 || (query[2] & 0x80) != 0 || u16::from_be_bytes([query[4], query[5]]) == 0 {
        return None;
    }
    let (domain, qend) = parse_dns_qname(query, 12)?;
    if qend + 4 > query.len()
        || u16::from_be_bytes([query[qend], query[qend + 1]]) != 1
        || u16::from_be_bytes([query[qend + 2], query[qend + 3]]) != 1
    {
        return None;
    }
    let fake_ip: Ipv4Addr = fake_ip_pool.allocate(&domain);
    let q = &query[12..qend + 4];
    let mut resp = Vec::with_capacity(12 + q.len() + 16);
    resp.extend_from_slice(&[
        query[0],
        query[1],
        0x81 | (query[2] & 0x01),
        0x80,
        0,
        1,
        0,
        1,
        0,
        0,
        0,
        0,
    ]);
    resp.extend_from_slice(q);
    resp.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
    resp.extend_from_slice(&fake_ip.octets());
    Some(resp)
}

fn parse_dns_qname(msg: &[u8], start: usize) -> Option<(String, usize)> {
    let mut pos = start;
    let mut labels = Vec::new();
    for _ in 0..64 {
        let len = *msg.get(pos)? as usize;
        pos += 1;
        if len == 0 {
            return (!labels.is_empty()).then(|| (labels.join("."), pos));
        }
        if len > 63 || pos + len > msg.len() {
            return None;
        }
        labels.push(
            std::str::from_utf8(&msg[pos..pos + len])
                .ok()?
                .to_ascii_lowercase(),
        );
        pos += len;
    }
    None
}
