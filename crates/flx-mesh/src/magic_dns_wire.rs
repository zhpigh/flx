//! Minimal RFC 1035 UDP DNS wire parser/responder for embedded MagicDNS (`A` & `PTR`).

use crate::magic_dns::{MAX_DNS_LABEL_LEN, MAX_FQDN_LEN, MagicDnsError, MagicDnsResolver};

const DNS_TYPE_A: u16 = 1;
const DNS_TYPE_PTR: u16 = 12;
const DNS_CLASS_IN: u16 = 1;

impl MagicDnsResolver {
    /// Answer a real RFC 1035 UDP DNS query (`A` or `PTR`) directly from the MagicDNS table.
    /// Returns NXDOMAIN (`RCODE=3`) when the peer is unknown, disconnected, or forgotten.
    pub fn answer_dns_packet(&self, req: &[u8]) -> Result<Vec<u8>, MagicDnsError> {
        if req.len() < 12 || req.len() > 512 {
            return Err(MagicDnsError::MalformedDnsPacket("invalid header length"));
        }
        if (req[2] & 0x80) != 0 {
            return Err(MagicDnsError::MalformedDnsPacket(
                "DNS response packet (QR=1) rejected",
            ));
        }
        let qdcount = u16::from_be_bytes([req[4], req[5]]);
        if qdcount != 1 {
            return Err(MagicDnsError::MalformedDnsPacket("qdcount must be 1"));
        }
        let (qname, next_pos) = decode_dns_name(req, 12)?;
        if next_pos + 4 > req.len() {
            return Err(MagicDnsError::MalformedDnsPacket("truncated question"));
        }
        let qtype = u16::from_be_bytes([req[next_pos], req[next_pos + 1]]);
        let qclass = u16::from_be_bytes([req[next_pos + 2], req[next_pos + 3]]);
        let question_slice = &req[12..next_pos + 4];
        let rd = req[2] & 0x01;

        let mut resp = Vec::with_capacity(128);
        resp.extend_from_slice(&req[0..2]); // Tx ID
        let mut rdata: Option<Vec<u8>> = None;
        if qclass == DNS_CLASS_IN {
            if qtype == DNS_TYPE_A {
                if let Some(ip) = self.resolve_a(&qname) {
                    rdata = Some(ip.octets().to_vec());
                }
            } else if qtype == DNS_TYPE_PTR
                && let Some(fqdn) = self.resolve_ptr(&qname)
            {
                rdata = Some(encode_dns_name(&fqdn));
            }
        }
        let (rcode, ancount) = if rdata.is_some() {
            (0u8, 1u16)
        } else {
            (3u8, 0u16)
        };
        resp.push(0x84 | rd); // QR=1, AA=1
        resp.push(rcode);
        resp.extend_from_slice(&1u16.to_be_bytes());
        resp.extend_from_slice(&ancount.to_be_bytes());
        resp.extend_from_slice(&0u16.to_be_bytes());
        resp.extend_from_slice(&0u16.to_be_bytes());
        resp.extend_from_slice(question_slice);

        if let Some(bytes) = rdata {
            resp.extend_from_slice(&[0xC0, 0x0C]); // Name pointer to QNAME at offset 12
            resp.extend_from_slice(&qtype.to_be_bytes());
            resp.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
            resp.extend_from_slice(&30u32.to_be_bytes()); // TTL 30s
            resp.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
            resp.extend_from_slice(&bytes);
        }
        Ok(resp)
    }
}

/// Build a minimal RFC 1035 DNS query packet for `qname` (`A` = 1, `PTR` = 12).
pub fn build_dns_query_packet(tx_id: u16, qname: &str, qtype: u16) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&[0x01, 0x00]); // RD=1
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&encode_dns_name(qname));
    pkt.extend_from_slice(&qtype.to_be_bytes());
    pkt.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    pkt
}

pub(crate) fn decode_dns_name(buf: &[u8], start: usize) -> Result<(String, usize), MagicDnsError> {
    let mut pos = start;
    let mut labels = Vec::new();
    let mut total_len = 0usize;
    loop {
        if pos >= buf.len() {
            return Err(MagicDnsError::MalformedDnsPacket("unterminated qname"));
        }
        let len = buf[pos] as usize;
        pos += 1;
        if len == 0 {
            break;
        }
        if len > MAX_DNS_LABEL_LEN || (len & 0xC0) != 0 || pos + len > buf.len() {
            return Err(MagicDnsError::MalformedDnsPacket("invalid label length"));
        }
        let lbl = std::str::from_utf8(&buf[pos..pos + len])
            .map_err(|_| MagicDnsError::MalformedDnsPacket("non-utf8 label"))?;
        total_len += len + 1;
        if total_len > MAX_FQDN_LEN {
            return Err(MagicDnsError::MalformedDnsPacket("qname too long"));
        }
        labels.push(lbl.to_ascii_lowercase());
        pos += len;
    }
    Ok((labels.join("."), pos))
}

pub(crate) fn encode_dns_name(fqdn: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(fqdn.len() + 2);
    for label in fqdn.trim_matches('.').split('.') {
        let b = label.as_bytes();
        out.push(b.len() as u8);
        out.extend_from_slice(b);
    }
    out.push(0);
    out
}
