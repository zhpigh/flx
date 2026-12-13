use std::collections::HashMap;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use flx_core::OutboundError;
use quinn::Endpoint;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use crate::dns_client::{DOH_MAX_BODY_LEN, DOH_MAX_HEADER_LEN};
use crate::dns_wire::{decode_dns_query, encode_dns_response};
use crate::quic_util::build_quic_server_config;
use crate::transport::build_tls_server_config;

/// Real local loopback DNS server supporting Do53 (UDP), DoT (TLS), DoH (HTTPS), and DoQ (QUIC).
#[derive(Debug)]
pub struct LocalDnsServer {
    pub listen_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl LocalDnsServer {
    pub async fn bind_do53_udp(
        bind_addr: SocketAddr,
        records: HashMap<String, Vec<IpAddr>>,
    ) -> std::io::Result<Self> {
        let sock = UdpSocket::bind(bind_addr).await?;
        let listen_addr = sock.local_addr()?;
        let records = Arc::new(records);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let join = tokio::spawn(async move {
            let mut buf = vec![0u8; 4096];
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = sock.recv_from(&mut buf) => {
                        if let Ok((n, peer)) = res
                            && let Ok(resp) = answer_query(&buf[..n], &records)
                        {
                            let _ = sock.send_to(&resp, peer).await;
                        }
                    }
                }
            }
        });
        Ok(Self {
            listen_addr,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub async fn bind_dot(
        bind_addr: SocketAddr,
        records: HashMap<String, Vec<IpAddr>>,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Self, OutboundError> {
        let cfg = build_tls_server_config(vec![cert_der], key_der, vec![b"dot".to_vec()])?;
        let acceptor = TlsAcceptor::from(Arc::new(cfg));
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let records = Arc::new(records);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        if let Ok((tcp, _)) = res {
                            let acc = acceptor.clone();
                            let recs = Arc::clone(&records);
                            tokio::spawn(async move {
                                if let Ok(mut tls) = acc.accept(tcp).await {
                                    let mut lb = [0u8; 2];
                                    if tls.read_exact(&mut lb).await.is_ok() {
                                        let mut q = vec![0u8; u16::from_be_bytes(lb) as usize];
                                        if tls.read_exact(&mut q).await.is_ok()
                                            && let Ok(resp) = answer_query(&q, &recs)
                                        {
                                            let _ = tls.write_all(&(resp.len() as u16).to_be_bytes()).await;
                                            let _ = tls.write_all(&resp).await;
                                            let _ = tls.flush().await;
                                        }
                                    }
                                }
                            });
                        } else {
                            break;
                        }
                    }
                }
            }
        });
        Ok(Self {
            listen_addr,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub async fn bind_doh(
        bind_addr: SocketAddr,
        records: HashMap<String, Vec<IpAddr>>,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Self, OutboundError> {
        let cfg = build_tls_server_config(vec![cert_der], key_der, vec![b"http/1.1".to_vec()])?;
        let acceptor = TlsAcceptor::from(Arc::new(cfg));
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let records = Arc::new(records);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        if let Ok((tcp, _)) = res {
                            let acc = acceptor.clone();
                            let recs = Arc::clone(&records);
                            tokio::spawn(async move {
                                let _ = handle_doh_conn(tcp, acc, &recs).await;
                            });
                        } else {
                            break;
                        }
                    }
                }
            }
        });
        Ok(Self {
            listen_addr,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub async fn bind_doq(
        bind_addr: SocketAddr,
        records: HashMap<String, Vec<IpAddr>>,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Self, OutboundError> {
        let cfg = build_quic_server_config(cert_der, key_der, vec![b"doq".to_vec()])?;
        let endpoint = Endpoint::server(cfg, bind_addr)?;
        let listen_addr = endpoint.local_addr()?;
        let records = Arc::new(records);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    incoming = endpoint.accept() => {
                        let Some(inc) = incoming else { break; };
                        let recs = Arc::clone(&records);
                        tokio::spawn(async move {
                            if let Ok(conn) = inc.await {
                                while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                                    let mut lb = [0u8; 2];
                                    if recv.read_exact(&mut lb).await.is_ok() {
                                        let mut q = vec![0u8; u16::from_be_bytes(lb) as usize];
                                        if recv.read_exact(&mut q).await.is_ok()
                                            && let Ok(resp) = answer_query(&q, &recs)
                                        {
                                            let _ = send.write_all(&(resp.len() as u16).to_be_bytes()).await;
                                            let _ = send.write_all(&resp).await;
                                            let _ = send.finish();
                                        }
                                    }
                                }
                            }
                        });
                    }
                }
            }
            endpoint.close(0u32.into(), b"shutdown");
        });
        Ok(Self {
            listen_addr,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}

async fn handle_doh_conn(
    tcp: TcpStream,
    acceptor: TlsAcceptor,
    records: &HashMap<String, Vec<IpAddr>>,
) -> std::io::Result<()> {
    let mut tls = acceptor.accept(tcp).await?;
    let mut head = Vec::with_capacity(512);
    let mut b = [0u8; 1];
    while head.len() < DOH_MAX_HEADER_LEN {
        tls.read_exact(&mut b).await?;
        head.push(b[0]);
        if head.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !head.ends_with(b"\r\n\r\n") {
        let _ = tls
            .write_all(b"HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n")
            .await;
        let _ = tls.shutdown().await;
        return Err(Error::new(
            ErrorKind::InvalidData,
            "DoH request header exceeded 4096 bytes",
        ));
    }
    let head_str = String::from_utf8_lossy(&head);
    let content_len = head_str
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    if content_len > DOH_MAX_BODY_LEN {
        let _ = tls
            .write_all(b"HTTP/1.1 413 Payload Too Large\r\nConnection: close\r\n\r\n")
            .await;
        let _ = tls.shutdown().await;
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("DoH request body {content_len} exceeds cap {DOH_MAX_BODY_LEN}"),
        ));
    }
    let mut body = vec![0u8; content_len];
    tls.read_exact(&mut body).await?;
    let resp = answer_query(&body, records)?;
    let http_resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/dns-message\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp.len()
    );
    tls.write_all(http_resp.as_bytes()).await?;
    tls.write_all(&resp).await?;
    tls.flush().await?;
    let _ = tls.shutdown().await;
    Ok(())
}

fn answer_query(packet: &[u8], records: &HashMap<String, Vec<IpAddr>>) -> Result<Vec<u8>, Error> {
    let (tx_id, domain, qtype) = decode_dns_query(packet)?;
    let ips = records
        .get(&domain.to_ascii_lowercase())
        .cloned()
        .unwrap_or_default();
    if ips.is_empty() {
        return Err(Error::new(ErrorKind::NotFound, "no record"));
    }
    encode_dns_response(tx_id, &domain, qtype, &ips, 60)
}
