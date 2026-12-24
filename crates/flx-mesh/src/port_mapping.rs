//! Router port-mapping wire codecs and probes:
//! - RFC 6887 PCP (Port Control Protocol) `MAP` request/response
//! - UPnP IGD SSDP `LOCATION` parser & SOAP `AddPortMapping` / `GetExternalIPAddress` codecs
//! - Unified cascade (`probe_best_port_mapping`: PCP -> NAT-PMP)

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::nat::{NatPortMapping, NatPortMappingProto};
use crate::stun_client::probe_nat_pmp_mapping;

/// RFC 6887 PCP protocol version (`2`).
pub const PCP_VERSION: u8 = 2;
/// RFC 6887 PCP `MAP` opcode (`1`).
pub const PCP_OPCODE_MAP: u8 = 1;
/// IANA UDP protocol number (`17`).
pub const PCP_PROTO_UDP: u8 = 17;
/// IANA TCP protocol number (`6`).
pub const PCP_PROTO_TCP: u8 = 6;
/// Fixed wire length of a PCP `MAP` request/response without options (24 header + 36 payload).
pub const PCP_MAP_PACKET_LEN: usize = 60;

/// Parameters for an RFC 6887 PCP `MAP` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcpMapRequest {
    pub client_ip: IpAddr,
    pub nonce: [u8; 12],
    pub protocol: u8,
    pub internal_port: u16,
    pub suggested_external_port: u16,
    pub suggested_external_ip: IpAddr,
    pub lifetime_secs: u32,
}

fn ip_to_pcp_16(ip: IpAddr) -> [u8; 16] {
    match ip {
        IpAddr::V6(v6) => v6.octets(),
        IpAddr::V4(v4) => v4.to_ipv6_mapped().octets(),
    }
}

/// Encode a 60-byte RFC 6887 PCP `MAP` request frame.
pub fn encode_pcp_map_request(req: &PcpMapRequest) -> [u8; PCP_MAP_PACKET_LEN] {
    let mut buf = [0u8; PCP_MAP_PACKET_LEN];
    buf[0] = PCP_VERSION;
    buf[1] = PCP_OPCODE_MAP & 0x7F; // R=0 (request)
    buf[4..8].copy_from_slice(&req.lifetime_secs.to_be_bytes());
    buf[8..24].copy_from_slice(&ip_to_pcp_16(req.client_ip));
    // MAP payload (36 bytes at offset 24..60)
    buf[24..36].copy_from_slice(&req.nonce);
    buf[36] = req.protocol;
    buf[40..42].copy_from_slice(&req.internal_port.to_be_bytes());
    buf[42..44].copy_from_slice(&req.suggested_external_port.to_be_bytes());
    buf[44..60].copy_from_slice(&ip_to_pcp_16(req.suggested_external_ip));
    buf
}

/// Decode a 60-byte RFC 6887 PCP `MAP` response frame, verifying version, R-bit,
/// result code (`0 == SUCCESS`), matching 96-bit mapping nonce, and non-zero external port.
pub fn decode_pcp_map_response(
    buf: &[u8],
    expected_nonce: &[u8; 12],
) -> Result<(NatPortMapping, IpAddr), Error> {
    if buf.len() < PCP_MAP_PACKET_LEN {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated PCP MAP response",
        ));
    }
    if buf[0] != PCP_VERSION || buf[1] != (0x80 | PCP_OPCODE_MAP) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "unexpected PCP version or opcode",
        ));
    }
    let result_code = buf[3];
    if result_code != 0 {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            format!("PCP gateway returned error code {result_code}"),
        ));
    }
    if &buf[24..36] != expected_nonce {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "PCP response mapping nonce mismatch",
        ));
    }
    let lease_secs = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let internal_port = u16::from_be_bytes([buf[40], buf[41]]);
    let external_port = u16::from_be_bytes([buf[42], buf[43]]);
    if external_port == 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "PCP assigned external port is 0",
        ));
    }
    let mut ip_octets = [0u8; 16];
    ip_octets.copy_from_slice(&buf[44..60]);
    let v6 = Ipv6Addr::from(ip_octets);
    let external_ip = v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4);
    Ok((
        NatPortMapping {
            protocol: NatPortMappingProto::Pcp,
            internal_port,
            external_port,
            lease_secs,
        },
        external_ip,
    ))
}

/// Send a real RFC 6887 PCP `MAP` UDP request to `gateway_addr` and decode the reply.
pub async fn probe_pcp_mapping(
    gateway_addr: SocketAddr,
    req: &PcpMapRequest,
    wait: Duration,
) -> Result<(NatPortMapping, IpAddr), Error> {
    let bind = if gateway_addr.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let sock = UdpSocket::bind(bind).await?;
    let wire = encode_pcp_map_request(req);
    sock.send_to(&wire, gateway_addr).await?;
    let mut buf = [0u8; 128];
    let (n, _) = timeout(wait, sock.recv_from(&mut buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "PCP probe timed out"))??;
    decode_pcp_map_response(&buf[..n], &req.nonce)
}

/// Cascade through router port-mapping protocols: PCP (RFC 6887) first, then NAT-PMP (RFC 6886).
pub async fn probe_best_port_mapping(
    gateway_addr: SocketAddr,
    client_ip: IpAddr,
    internal_port: u16,
    lease_secs: u32,
    wait: Duration,
) -> Result<NatPortMapping, Error> {
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
    let pcp_req = PcpMapRequest {
        client_ip,
        nonce,
        protocol: PCP_PROTO_UDP,
        internal_port,
        suggested_external_port: internal_port,
        suggested_external_ip: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        lifetime_secs: lease_secs,
    };
    if let Ok((mapping, _)) = probe_pcp_mapping(gateway_addr, &pcp_req, wait).await {
        return Ok(mapping);
    }
    probe_nat_pmp_mapping(gateway_addr, internal_port, lease_secs, wait).await
}

/// Build an injection-safe UPnP IGD SOAP `AddPortMapping` XML request body.
pub fn build_upnp_add_port_mapping_soap(
    service_type: &str,
    mapping: &NatPortMapping,
    internal_client: Ipv4Addr,
    description: &str,
) -> Result<String, Error> {
    validate_xml_safe(service_type, "service_type")?;
    validate_xml_safe(description, "description")?;
    if mapping.internal_port == 0 || mapping.external_port == 0 {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "UPnP port mapping ports must be non-zero",
        ));
    }
    Ok(format!(
        concat!(
            "<?xml version=\"1.0\"?>",
            "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" ",
            "s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">",
            "<s:Body><u:AddPortMapping xmlns:u=\"{svc}\">",
            "<NewRemoteHost></NewRemoteHost>",
            "<NewExternalPort>{ext}</NewExternalPort>",
            "<NewProtocol>UDP</NewProtocol>",
            "<NewInternalPort>{int}</NewInternalPort>",
            "<NewInternalClient>{client}</NewInternalClient>",
            "<NewEnabled>1</NewEnabled>",
            "<NewPortMappingDescription>{desc}</NewPortMappingDescription>",
            "<NewLeaseDuration>{lease}</NewLeaseDuration>",
            "</u:AddPortMapping></s:Body></s:Envelope>"
        ),
        svc = service_type,
        ext = mapping.external_port,
        int = mapping.internal_port,
        client = internal_client,
        desc = description,
        lease = mapping.lease_secs,
    ))
}

/// Extract a sanitized `http://` `LOCATION` URL from a UPnP IGD SSDP discovery response.
pub fn parse_upnp_ssdp_location(response: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(response).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(':')
            && k.eq_ignore_ascii_case("LOCATION")
        {
            let url = v.trim();
            if (url.starts_with("http://") || url.starts_with("https://"))
                && url.len() <= 512
                && !url.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                return Some(url.to_string());
            }
        }
    }
    None
}

/// Extract `<NewExternalIPAddress>` from a UPnP IGD `GetExternalIPAddressResponse` SOAP body.
pub fn parse_upnp_external_ip_soap(xml: &[u8]) -> Option<Ipv4Addr> {
    let text = std::str::from_utf8(xml).ok()?;
    let start_tag = "<NewExternalIPAddress>";
    let end_tag = "</NewExternalIPAddress>";
    let start = text.find(start_tag)? + start_tag.len();
    let rest = &text[start..];
    let end = rest.find(end_tag)?;
    rest[..end].trim().parse::<Ipv4Addr>().ok()
}

fn validate_xml_safe(val: &str, field: &str) -> Result<(), Error> {
    if val.is_empty()
        || val.len() > 256
        || val
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | '&' | '"' | '\'' | '\r' | '\n'))
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("unsafe XML characters in UPnP {field}"),
        ));
    }
    Ok(())
}
