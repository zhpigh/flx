use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Supported DNS record types for encrypted DNS resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum DnsRecordType {
    A = 1,
    AAAA = 28,
}

/// Decoded DNS answer record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsAnswer {
    pub name: String,
    pub ip: IpAddr,
    pub ttl: u32,
}

/// Encode a minimal RFC 1035 DNS standard query message (RD=1, 1 question).
pub fn encode_dns_query(tx_id: u16, domain: &str, qtype: DnsRecordType) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&tx_id.to_be_bytes());
    out.extend_from_slice(&0x0100u16.to_be_bytes()); // standard query, RD=1
    out.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // AN/NS/AR=0
    encode_dns_name(domain, &mut out)?;
    out.extend_from_slice(&(qtype as u16).to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes()); // QCLASS=IN
    Ok(out)
}

/// Parse the question `(tx_id, domain, qtype)` from an incoming RFC 1035 DNS query.
pub fn decode_dns_query(packet: &[u8]) -> Result<(u16, String, u16), Error> {
    if packet.len() < 12 {
        return Err(Error::new(ErrorKind::UnexpectedEof, "truncated DNS header"));
    }
    let tx_id = u16::from_be_bytes([packet[0], packet[1]]);
    let (domain, next) = decode_dns_name(packet, 12)?;
    if packet.len() < next + 4 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated DNS question",
        ));
    }
    let qtype = u16::from_be_bytes([packet[next], packet[next + 1]]);
    Ok((tx_id, domain, qtype))
}

/// Encode an RFC 1035 DNS response containing one or more A/AAAA answers matching a query.
pub fn encode_dns_response(
    tx_id: u16,
    domain: &str,
    qtype: u16,
    ips: &[IpAddr],
    ttl: u32,
) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(128);
    out.extend_from_slice(&tx_id.to_be_bytes());
    out.extend_from_slice(&0x8180u16.to_be_bytes()); // QR=1, RD=1, RA=1, NOERROR
    out.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
    out.extend_from_slice(&(ips.len() as u16).to_be_bytes()); // ANCOUNT
    out.extend_from_slice(&[0, 0, 0, 0]);
    encode_dns_name(domain, &mut out)?;
    out.extend_from_slice(&qtype.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    for ip in ips {
        out.extend_from_slice(&[0xC0, 0x0C]); // compression pointer to QNAME at offset 12
        match ip {
            IpAddr::V4(v4) => {
                out.extend_from_slice(&1u16.to_be_bytes()); // A
                out.extend_from_slice(&1u16.to_be_bytes()); // IN
                out.extend_from_slice(&ttl.to_be_bytes());
                out.extend_from_slice(&4u16.to_be_bytes());
                out.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                out.extend_from_slice(&28u16.to_be_bytes()); // AAAA
                out.extend_from_slice(&1u16.to_be_bytes()); // IN
                out.extend_from_slice(&ttl.to_be_bytes());
                out.extend_from_slice(&16u16.to_be_bytes());
                out.extend_from_slice(&v6.octets());
            }
        }
    }
    Ok(out)
}

/// Decode all A/AAAA answer records from an RFC 1035 DNS response packet.
pub fn decode_dns_response(packet: &[u8]) -> Result<(u16, Vec<DnsAnswer>), Error> {
    if packet.len() < 12 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated DNS response",
        ));
    }
    let tx_id = u16::from_be_bytes([packet[0], packet[1]]);
    let qdcount = u16::from_be_bytes([packet[4], packet[5]]) as usize;
    let ancount = u16::from_be_bytes([packet[6], packet[7]]) as usize;

    let mut pos = 12usize;
    for _ in 0..qdcount {
        let (_, next) = decode_dns_name(packet, pos)?;
        pos = next + 4;
        if pos > packet.len() {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated DNS question",
            ));
        }
    }

    let mut answers = Vec::with_capacity(ancount);
    for _ in 0..ancount {
        let (name, next) = decode_dns_name(packet, pos)?;
        if next + 10 > packet.len() {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated DNS RR header",
            ));
        }
        let rtype = u16::from_be_bytes([packet[next], packet[next + 1]]);
        let ttl = u32::from_be_bytes([
            packet[next + 4],
            packet[next + 5],
            packet[next + 6],
            packet[next + 7],
        ]);
        let rdlen = u16::from_be_bytes([packet[next + 8], packet[next + 9]]) as usize;
        let rdata_start = next + 10;
        let rdata_end = rdata_start + rdlen;
        if rdata_end > packet.len() {
            return Err(Error::new(ErrorKind::UnexpectedEof, "truncated DNS RDATA"));
        }
        if rtype == 1 && rdlen == 4 {
            let ip = Ipv4Addr::new(
                packet[rdata_start],
                packet[rdata_start + 1],
                packet[rdata_start + 2],
                packet[rdata_start + 3],
            );
            answers.push(DnsAnswer {
                name,
                ip: IpAddr::V4(ip),
                ttl,
            });
        } else if rtype == 28 && rdlen == 16 {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&packet[rdata_start..rdata_end]);
            answers.push(DnsAnswer {
                name,
                ip: IpAddr::V6(Ipv6Addr::from(octets)),
                ttl,
            });
        }
        pos = rdata_end;
    }
    Ok((tx_id, answers))
}

fn encode_dns_name(domain: &str, out: &mut Vec<u8>) -> Result<(), Error> {
    for label in domain.trim().trim_matches('.').split('.') {
        if label.is_empty() {
            continue;
        }
        let bytes = label.as_bytes();
        if bytes.len() > 63 {
            return Err(Error::new(ErrorKind::InvalidInput, "DNS label > 63 bytes"));
        }
        out.push(bytes.len() as u8);
        out.extend_from_slice(bytes);
    }
    out.push(0x00);
    Ok(())
}

fn decode_dns_name(packet: &[u8], start: usize) -> Result<(String, usize), Error> {
    let mut labels = Vec::new();
    let mut pos = start;
    let mut jumped = false;
    let mut return_pos = start;
    let mut hops = 0usize;

    loop {
        if pos >= packet.len() || hops > 32 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid DNS name pointer",
            ));
        }
        let len = packet[pos];
        if len == 0 {
            if !jumped {
                return_pos = pos + 1;
            }
            break;
        }
        if (len & 0xC0) == 0xC0 {
            if pos + 1 >= packet.len() {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated DNS pointer",
                ));
            }
            let offset = (((len & 0x3F) as usize) << 8) | (packet[pos + 1] as usize);
            if !jumped {
                return_pos = pos + 2;
                jumped = true;
            }
            pos = offset;
            hops += 1;
            continue;
        }
        let end = pos + 1 + len as usize;
        if end > packet.len() {
            return Err(Error::new(ErrorKind::UnexpectedEof, "truncated DNS label"));
        }
        let label = std::str::from_utf8(&packet[pos + 1..end])
            .map_err(|_| Error::new(ErrorKind::InvalidData, "non-utf8 DNS label"))?;
        labels.push(label.to_ascii_lowercase());
        pos = end;
    }
    Ok((labels.join("."), return_pos))
}
