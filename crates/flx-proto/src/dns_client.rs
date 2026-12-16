use std::io::Error;
use std::net::SocketAddr;
use std::sync::Arc;

use flx_core::{DnsHealthWatchdog, OutboundError};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio_rustls::TlsConnector;

use crate::addr::fill_random;
use crate::dns_wire::{DnsAnswer, DnsRecordType, decode_dns_response, encode_dns_query};
use crate::quic_util::{build_quic_client_config, create_client_endpoint};
use crate::transport::{TlsConfig, build_tls_client_config};

pub use crate::dns_server::LocalDnsServer;

/// Hard cap on RFC 8484 DoH DNS wire message body (65535 bytes) to prevent untrusted OOM.
pub const DOH_MAX_BODY_LEN: usize = 65_535;
pub const DOH_MAX_HEADER_LEN: usize = 4096;

/// Encrypted & plain DNS upstream transports (`Do53` UDP/TCP, `DoH`, `DoT`, `DoQ`).
#[derive(Debug, Clone)]
pub enum DnsUpstream {
    Do53Udp(SocketAddr),
    Do53Tcp(SocketAddr),
    DoT {
        addr: SocketAddr,
        tls: TlsConfig,
    },
    DoH {
        addr: SocketAddr,
        host: String,
        path: String,
        tls: TlsConfig,
    },
    DoQ {
        addr: SocketAddr,
        tls: TlsConfig,
    },
}

/// Unified encrypted DNS client supporting Do53 (UDP/TCP), DoH, DoT, and DoQ.
#[derive(Debug, Clone)]
pub struct DnsClient {
    upstream: DnsUpstream,
    watchdog: Option<DnsHealthWatchdog>,
}

impl DnsClient {
    pub fn new(upstream: DnsUpstream) -> Self {
        Self {
            upstream,
            watchdog: None,
        }
    }

    pub fn with_watchdog(mut self, watchdog: DnsHealthWatchdog) -> Self {
        self.watchdog = Some(watchdog);
        self
    }

    /// Resolve a domain over the configured DNS transport and return A/AAAA answers.
    pub async fn resolve(
        &self,
        domain: &str,
        qtype: DnsRecordType,
    ) -> Result<Vec<DnsAnswer>, OutboundError> {
        let mut id_bytes = [0u8; 2];
        fill_random(&mut id_bytes)?;
        let tx_id = u16::from_be_bytes(id_bytes);
        let query = encode_dns_query(tx_id, domain, qtype)?;
        let resp_res = match &self.upstream {
            DnsUpstream::Do53Udp(addr) => exchange_do53_udp(*addr, &query).await,
            DnsUpstream::Do53Tcp(addr) => exchange_do53_tcp(*addr, &query).await,
            DnsUpstream::DoT { addr, tls } => exchange_dot(*addr, tls, &query).await,
            DnsUpstream::DoH {
                addr,
                host,
                path,
                tls,
            } => exchange_doh(*addr, host, path, tls, &query).await,
            DnsUpstream::DoQ { addr, tls } => exchange_doq(*addr, tls, &query).await,
        };
        let resp = match resp_res {
            Ok(r) => r,
            Err(err) => {
                if let Some(ref wd) = self.watchdog {
                    wd.record_upstream_timeout();
                }
                return Err(err);
            }
        };
        let (resp_id, answers) = decode_dns_response(&resp)?;
        if resp_id != tx_id {
            return Err(OutboundError::HandshakeFailed(
                "DNS tx_id mismatch".to_string(),
            ));
        }
        if let Some(ref wd) = self.watchdog {
            let expect_public = crate::transport::is_public_domain(domain);
            for ans in &answers {
                if let Err(anomaly) = wd.observe_upstream_answer(ans.ip, expect_public) {
                    return Err(OutboundError::HandshakeFailed(format!(
                        "DNS watchdog rejected upstream answer ({anomaly:?})"
                    )));
                }
            }
        }
        Ok(answers)
    }
}

async fn exchange_do53_udp(addr: SocketAddr, query: &[u8]) -> Result<Vec<u8>, OutboundError> {
    let bind: SocketAddr = if addr.is_ipv6() {
        ([0, 0, 0, 0, 0, 0, 0, 0], 0).into()
    } else {
        ([0, 0, 0, 0], 0).into()
    };
    let sock = UdpSocket::bind(bind).await?;
    sock.send_to(query, addr).await?;
    let mut buf = vec![0u8; 4096];
    let (n, _) = sock.recv_from(&mut buf).await?;
    buf.truncate(n);
    Ok(buf)
}

async fn exchange_do53_tcp(addr: SocketAddr, query: &[u8]) -> Result<Vec<u8>, OutboundError> {
    let mut tcp = TcpStream::connect(addr).await?;
    tcp.write_all(&(query.len() as u16).to_be_bytes()).await?;
    tcp.write_all(query).await?;
    tcp.flush().await?;
    let mut len_buf = [0u8; 2];
    tcp.read_exact(&mut len_buf).await?;
    let mut resp = vec![0u8; u16::from_be_bytes(len_buf) as usize];
    tcp.read_exact(&mut resp).await?;
    Ok(resp)
}

async fn exchange_dot(
    addr: SocketAddr,
    tls: &TlsConfig,
    query: &[u8],
) -> Result<Vec<u8>, OutboundError> {
    let tcp = TcpStream::connect(addr).await?;
    let cfg = build_tls_client_config(tls)?;
    let connector = TlsConnector::from(Arc::new(cfg));
    let sni = ServerName::try_from(tls.sni.clone())
        .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;
    let mut stream = connector
        .connect(sni, tcp)
        .await
        .map_err(|e| OutboundError::HandshakeFailed(format!("DoT TLS handshake: {e}")))?;
    stream
        .write_all(&(query.len() as u16).to_be_bytes())
        .await?;
    stream.write_all(query).await?;
    stream.flush().await?;
    let mut len_buf = [0u8; 2];
    stream.read_exact(&mut len_buf).await?;
    let mut resp = vec![0u8; u16::from_be_bytes(len_buf) as usize];
    stream.read_exact(&mut resp).await?;
    Ok(resp)
}

async fn exchange_doh(
    addr: SocketAddr,
    host: &str,
    path: &str,
    tls: &TlsConfig,
    query: &[u8],
) -> Result<Vec<u8>, OutboundError> {
    let tcp = TcpStream::connect(addr).await?;
    let cfg = build_tls_client_config(tls)?;
    let connector = TlsConnector::from(Arc::new(cfg));
    let sni = ServerName::try_from(tls.sni.clone())
        .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;
    let mut stream = connector
        .connect(sni, tcp)
        .await
        .map_err(|e| OutboundError::HandshakeFailed(format!("DoH TLS handshake: {e}")))?;

    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/dns-message\r\nAccept: application/dns-message\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        query.len()
    );
    stream.write_all(req.as_bytes()).await?;
    stream.write_all(query).await?;
    stream.flush().await?;

    let mut head = Vec::with_capacity(512);
    let mut b = [0u8; 1];
    while head.len() < DOH_MAX_HEADER_LEN {
        stream.read_exact(&mut b).await?;
        head.push(b[0]);
        if head.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !head.ends_with(b"\r\n\r\n") {
        return Err(OutboundError::HandshakeFailed(
            "DoH HTTP response header exceeded 4096 bytes".to_string(),
        ));
    }
    let head_str = String::from_utf8_lossy(&head);
    if !head_str.lines().next().unwrap_or("").contains(" 200") {
        return Err(OutboundError::HandshakeFailed(format!(
            "DoH HTTP status error: {}",
            head_str.lines().next().unwrap_or("")
        )));
    }
    let content_len = head_str
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().ok())
                .flatten()
        })
        .ok_or_else(|| OutboundError::HandshakeFailed("DoH missing Content-Length".to_string()))?;
    if content_len > DOH_MAX_BODY_LEN {
        return Err(OutboundError::HandshakeFailed(format!(
            "DoH Content-Length {content_len} exceeds cap {DOH_MAX_BODY_LEN}"
        )));
    }
    let mut body = vec![0u8; content_len];
    stream.read_exact(&mut body).await?;
    Ok(body)
}

async fn exchange_doq(
    addr: SocketAddr,
    tls: &TlsConfig,
    query: &[u8],
) -> Result<Vec<u8>, OutboundError> {
    let mut doq_tls = tls.clone();
    if doq_tls.alpn.is_empty() {
        doq_tls.alpn = vec![b"doq".to_vec()];
    }
    let client_cfg = build_quic_client_config(&doq_tls)?;
    let mut endpoint = create_client_endpoint(addr)?;
    endpoint.set_default_client_config(client_cfg);
    let conn = endpoint
        .connect(addr, &doq_tls.sni)
        .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?
        .await
        .map_err(|e| OutboundError::HandshakeFailed(format!("DoQ connect: {e}")))?;
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| OutboundError::HandshakeFailed(format!("DoQ stream: {e}")))?;
    send.write_all(&(query.len() as u16).to_be_bytes())
        .await
        .map_err(Error::other)?;
    send.write_all(query).await.map_err(Error::other)?;
    send.finish()
        .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;

    let mut len_buf = [0u8; 2];
    recv.read_exact(&mut len_buf)
        .await
        .map_err(|e| OutboundError::HandshakeFailed(format!("DoQ read len: {e}")))?;
    let mut resp = vec![0u8; u16::from_be_bytes(len_buf) as usize];
    recv.read_exact(&mut resp)
        .await
        .map_err(|e| OutboundError::HandshakeFailed(format!("DoQ read body: {e}")))?;
    conn.close(0u32.into(), b"done");
    Ok(resp)
}
