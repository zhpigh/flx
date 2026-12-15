use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bytes::Bytes;
use flx_core::OutboundError;
use quinn::{Connection, Endpoint};
use sha2::{Digest, Sha256};
use tokio::io::copy_bidirectional;
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::addr::{encode_quic_varint, read_quic_varint};
use crate::anytls_wire::constant_time_eq_32;
use crate::hysteria2::{
    BrutalConfig, HY2_AUTH_STATUS, HY2_MAX_ADDR_LEN, HY2_MAX_PAD_LEN, HY2_TCP_STREAM_TYPE,
    Hysteria2UdpPacket, UdpFragmentReassembler,
};
use crate::quic_util::{QuicBidiStream, build_quic_server_config};

/// Live counters emitted by `Hysteria2Server` for zero-mock loopback verification.
#[derive(Debug, Default)]
pub struct Hysteria2ServerStats {
    pub auth_ok: AtomicU64,
    pub auth_failed: AtomicU64,
    pub streams_opened: AtomicU64,
}

/// Real local Hysteria2 QUIC server (`quinn::Endpoint`) supporting `/auth`, TCP streams & UDP datagrams.
#[derive(Debug)]
pub struct Hysteria2Server {
    pub listen_addr: SocketAddr,
    pub stats: Arc<Hysteria2ServerStats>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl Hysteria2Server {
    pub async fn bind(
        bind_addr: SocketAddr,
        password: impl Into<String>,
        brutal: BrutalConfig,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Self, OutboundError> {
        Self::bind_with_upstream_override(bind_addr, password, brutal, cert_der, key_der, None)
            .await
    }

    pub async fn bind_with_upstream_override(
        bind_addr: SocketAddr,
        password: impl Into<String>,
        brutal: BrutalConfig,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
        upstream_override: Option<SocketAddr>,
    ) -> Result<Self, OutboundError> {
        let server_cfg = build_quic_server_config(cert_der, key_der, vec![b"h3".to_vec()])?;
        let endpoint = Endpoint::server(server_cfg, bind_addr)?;
        let listen_addr = endpoint.local_addr()?;
        let expected_hash: [u8; 32] = Sha256::digest(password.into().as_bytes()).into();
        let stats = Arc::new(Hysteria2ServerStats::default());
        let stats_loop = Arc::clone(&stats);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    incoming = endpoint.accept() => {
                        let Some(inc) = incoming else { break; };
                        let st = Arc::clone(&stats_loop);
                        tokio::spawn(async move {
                            if let Ok(conn) = inc.await {
                                let _ = handle_hy2_conn(conn, expected_hash, brutal, upstream_override, st).await;
                            }
                        });
                    }
                }
            }
            endpoint.close(0u32.into(), b"shutdown");
        });
        Ok(Self {
            listen_addr,
            stats,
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

const HY2_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

async fn handle_hy2_conn(
    conn: Connection,
    expected_pw_hash: [u8; 32],
    brutal: BrutalConfig,
    upstream_override: Option<SocketAddr>,
    stats: Arc<Hysteria2ServerStats>,
) -> std::io::Result<()> {
    let (mut auth_send, mut auth_recv) =
        tokio::time::timeout(HY2_HANDSHAKE_TIMEOUT, conn.accept_bi())
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "Hy2 auth accept timeout"))?
            .map_err(Error::other)?;
    let req = tokio::time::timeout(HY2_HANDSHAKE_TIMEOUT, auth_recv.read_to_end(4096))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "Hy2 auth read timeout"))?
        .map_err(Error::other)?;
    let req_str = String::from_utf8_lossy(&req);
    let auth_ok = req_str.starts_with("POST /auth")
        && req_str.lines().any(|l| {
            l.split_once(':').is_some_and(|(k, v)| {
                if !k.trim().eq_ignore_ascii_case("hysteria-auth") {
                    return false;
                }
                let got_hash: [u8; 32] = Sha256::digest(v.trim().as_bytes()).into();
                constant_time_eq_32(&got_hash, &expected_pw_hash)
            })
        });
    if !auth_ok {
        stats.auth_failed.fetch_add(1, Ordering::Relaxed);
        let _ = auth_send.write_all(b"HTTP/3 403 Forbidden\r\n\r\n").await;
        let _ = auth_send.finish();
        let _ = tokio::time::timeout(Duration::from_millis(80), auth_send.stopped()).await;
        return Err(Error::new(ErrorKind::PermissionDenied, "Hy2 auth failed"));
    }
    stats.auth_ok.fetch_add(1, Ordering::Relaxed);
    let resp = format!(
        "HTTP/3 {HY2_AUTH_STATUS} OK\r\nHysteria-UDP: true\r\nHysteria-CC-RX: {}\r\nHysteria-Padding: ok\r\n\r\n",
        brutal.rx_bps
    );
    auth_send
        .write_all(resp.as_bytes())
        .await
        .map_err(Error::other)?;
    auth_send.finish().map_err(Error::other)?;

    let dgram_conn = conn.clone();
    tokio::spawn(async move {
        let mut reassembler = UdpFragmentReassembler::default();
        while let Ok(raw) = dgram_conn.read_datagram().await {
            if let Ok(pkt) = Hysteria2UdpPacket::decode(&raw) {
                let sid = pkt.session_id;
                let pid = pkt.packet_id;
                if let Some((addr, payload)) = reassembler.push(pkt) {
                    let reply = Hysteria2UdpPacket {
                        session_id: sid,
                        packet_id: pid,
                        frag_id: 0,
                        frag_count: 1,
                        addr,
                        payload,
                    };
                    if let Ok(encoded) = reply.encode() {
                        let _ = dgram_conn.send_datagram(Bytes::from(encoded));
                    }
                }
            }
        }
    });

    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let up_override = upstream_override;
        let st = Arc::clone(&stats);
        tokio::spawn(async move {
            let Ok(stream_type) = read_quic_varint(&mut recv).await else {
                return;
            };
            if stream_type != HY2_TCP_STREAM_TYPE {
                return;
            }
            let Ok(addr_len) = read_quic_varint(&mut recv).await else {
                return;
            };
            if addr_len == 0 || addr_len > HY2_MAX_ADDR_LEN as u64 {
                return;
            }
            let mut addr_bytes = vec![0u8; addr_len as usize];
            if recv.read_exact(&mut addr_bytes).await.is_err() {
                return;
            }
            let Ok(pad_len) = read_quic_varint(&mut recv).await else {
                return;
            };
            if pad_len > HY2_MAX_PAD_LEN as u64 {
                return;
            }
            if pad_len > 0 {
                let mut pad = vec![0u8; pad_len as usize];
                if recv.read_exact(&mut pad).await.is_err() {
                    return;
                }
            }
            let addr_str = String::from_utf8_lossy(&addr_bytes).into_owned();
            let connect_res = match up_override {
                Some(sa) => TcpStream::connect(sa).await,
                None => TcpStream::connect(addr_str.as_str()).await,
            };
            match connect_res {
                Ok(mut upstream) => {
                    st.streams_opened.fetch_add(1, Ordering::Relaxed);
                    if send.write_all(&[0x00, 0x00, 0x00]).await.is_err() {
                        return;
                    }
                    let mut bidi = QuicBidiStream::new(send, recv);
                    let _ = copy_bidirectional(&mut bidi, &mut upstream).await;
                }
                Err(e) => {
                    let msg = e.to_string();
                    let mut err_resp = vec![0x01];
                    let _ = encode_quic_varint(msg.len() as u64, &mut err_resp);
                    err_resp.extend_from_slice(msg.as_bytes());
                    err_resp.push(0x00);
                    let _ = send.write_all(&err_resp).await;
                    let _ = send.finish();
                }
            }
        });
    }
    Ok(())
}
