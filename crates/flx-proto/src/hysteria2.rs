use std::io::Error;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex as StdMutex};

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, TargetAddr};
use quinn::{Connection, Endpoint};
use tokio::sync::Mutex as AsyncMutex;

use crate::addr::{encode_quic_varint, fill_random, read_quic_varint};
use crate::quic_util::{QuicBidiStream, connect_quic_with_bootstrap};
use crate::transport::{BootstrapResolver, TlsConfig};

pub use crate::hysteria2_server::{Hysteria2Server, Hysteria2ServerStats};
pub use crate::hysteria2_udp::{Hysteria2UdpPacket, UdpFragmentReassembler};

pub const HY2_TCP_STREAM_TYPE: u64 = 0x401;
pub(crate) const HY2_AUTH_STATUS: u16 = 233;
pub const HY2_MAX_ADDR_LEN: usize = 2048;
pub const HY2_MAX_MSG_LEN: usize = 4096;
pub const HY2_MAX_PAD_LEN: usize = 65_536;
pub const HY2_MAX_PENDING_FRAGMENTS: usize = 256;

/// Brutal congestion control bandwidth negotiation parameters for Hysteria2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrutalConfig {
    pub tx_bps: u64,
    pub rx_bps: u64,
}

impl Default for BrutalConfig {
    fn default() -> Self {
        Self {
            tx_bps: 100_000_000,
            rx_bps: 100_000_000,
        }
    }
}

enum Hy2StreamOpenError {
    /// Remote server explicitly rejected TCP target (`status != 0x00`); QUIC tunnel remains healthy.
    TargetRejected(OutboundError),
    /// Underlying QUIC transport/stream error; pooled connection may be stale/dead.
    Transport(OutboundError),
}

impl Hy2StreamOpenError {
    fn into_outbound_error(self) -> OutboundError {
        match self {
            Self::TargetRejected(e) | Self::Transport(e) => e,
        }
    }
}

/// Real Hysteria2 over QUIC (`quinn`) outbound with Brutal CC negotiation, `/auth`, TCP & UDP.
///
/// Serializes initial QUIC pool population via `dial_lock` (P1-1) so concurrent callers never
/// race and kill each other's live multiplexed connections, and distinguishes remote target
/// rejection (`status != 0x00`) from QUIC transport breakage so healthy shared tunnels survive.
#[derive(Debug)]
pub struct Hysteria2Outbound {
    name: String,
    server: TargetAddr,
    password: String,
    brutal: BrutalConfig,
    tls: TlsConfig,
    bootstrap: Option<Arc<BootstrapResolver>>,
    dial_lock: AsyncMutex<()>,
    pool: StdMutex<Option<(Endpoint, Connection)>>,
}

impl Hysteria2Outbound {
    pub fn new(
        name: impl Into<String>,
        server: SocketAddr,
        password: impl Into<String>,
        brutal: BrutalConfig,
        tls: TlsConfig,
    ) -> Self {
        Self::with_target(name, TargetAddr::Socket(server), password, brutal, tls)
    }

    pub fn with_target(
        name: impl Into<String>,
        server: TargetAddr,
        password: impl Into<String>,
        brutal: BrutalConfig,
        mut tls: TlsConfig,
    ) -> Self {
        if tls.alpn.is_empty() {
            tls.alpn = vec![b"h3".to_vec()];
        }
        Self {
            name: name.into(),
            server,
            password: password.into(),
            brutal,
            tls,
            bootstrap: None,
            dial_lock: AsyncMutex::new(()),
            pool: StdMutex::new(None),
        }
    }

    pub fn with_global_bootstrap_dns(mut self) -> Self {
        self.bootstrap = Some(BootstrapResolver::global());
        self
    }

    pub fn with_bootstrap_resolver(mut self, resolver: Arc<BootstrapResolver>) -> Self {
        self.bootstrap = Some(resolver);
        self
    }

    /// Establish a QUIC connection (with optional BootstrapResolver anti-DNS-pollution failover)
    /// and perform Hysteria2 HTTP/3 `POST /auth` handshake expecting strict status `233`.
    pub async fn connect_authenticated(
        &self,
    ) -> Result<(Endpoint, Connection, u64), OutboundError> {
        if self.password.contains('\r') || self.password.contains('\n') {
            return Err(OutboundError::HandshakeFailed(
                "Hy2 auth password contains forbidden CR/LF characters".to_string(),
            ));
        }
        let (endpoint, conn) =
            connect_quic_with_bootstrap(&self.server, &self.tls, self.bootstrap.as_deref()).await?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("Hy2 auth stream: {e}")))?;
        let mut pad = [0u8; 12];
        fill_random(&mut pad)?;
        let pad_hex: String = pad.iter().map(|b| format!("{b:02x}")).collect();
        let req = format!(
            "POST /auth HTTP/3\r\nHost: hysteria\r\nHysteria-Auth: {}\r\nHysteria-CC-RX: {}\r\nHysteria-Padding: {}\r\n\r\n",
            self.password, self.brutal.rx_bps, pad_hex
        );
        send.write_all(req.as_bytes()).await.map_err(Error::other)?;
        send.finish()
            .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;

        let resp_bytes = recv
            .read_to_end(4096)
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("Hy2 auth read: {e}")))?;
        let resp_str = String::from_utf8_lossy(&resp_bytes);
        let status_line = resp_str.lines().next().unwrap_or("");
        let mut parts = status_line.split_whitespace();
        let proto_ok = parts.next() == Some("HTTP/3");
        let code_ok = parts.next().and_then(|s| s.parse::<u16>().ok()) == Some(HY2_AUTH_STATUS);
        if !proto_ok || !code_ok {
            conn.close(0u32.into(), b"auth_rejected");
            return Err(OutboundError::HandshakeFailed(format!(
                "Hy2 auth rejected (expected HTTP/3 {HY2_AUTH_STATUS}): {status_line}"
            )));
        }
        let server_rx = resp_str
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("hysteria-cc-rx") {
                    v.trim().parse::<u64>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(self.brutal.tx_bps);
        Ok((endpoint, conn, server_rx))
    }

    fn take_live_pooled_conn(&self) -> Option<Connection> {
        let mut guard = self.pool.lock().ok()?;
        if let Some((_, ref conn)) = *guard {
            if conn.close_reason().is_none() {
                return Some(conn.clone());
            }
            *guard = None;
        }
        None
    }

    async fn get_or_connect_pooled(&self) -> Result<(Connection, bool), OutboundError> {
        if let Some(conn) = self.take_live_pooled_conn() {
            return Ok((conn, true));
        }
        let _dial_guard = self.dial_lock.lock().await;
        if let Some(conn) = self.take_live_pooled_conn() {
            return Ok((conn, true));
        }
        let (endpoint, conn, _cc_rx) = self.connect_authenticated().await?;
        let shared = conn.clone();
        if let Ok(mut guard) = self.pool.lock() {
            // Only populate if empty or stale; never call `old.close(...)` on a live connection.
            let should_install = match *guard {
                Some((_, ref existing)) => existing.close_reason().is_some(),
                None => true,
            };
            if should_install {
                *guard = Some((endpoint, conn));
            }
        }
        Ok((shared, false))
    }

    fn evict_pooled_conn_if_same(&self, failed: &Connection) {
        if let Ok(mut guard) = self.pool.lock()
            && let Some((_, ref existing)) = *guard
            && existing.stable_id() == failed.stable_id()
            && let Some((_, evicted)) = guard.take()
            && evicted.close_reason().is_none()
        {
            evicted.close(0u32.into(), b"transport_error");
        }
    }

    /// Open a Hysteria2 TCP proxy stream (`0x401 + addr + padding`) on an authenticated QUIC conn.
    pub async fn open_tcp_stream(
        conn: &Connection,
        target: &TargetAddr,
    ) -> Result<BoxedStream, OutboundError> {
        Self::open_tcp_stream_classified(conn, target)
            .await
            .map_err(Hy2StreamOpenError::into_outbound_error)
    }

    async fn open_tcp_stream_classified(
        conn: &Connection,
        target: &TargetAddr,
    ) -> Result<BoxedStream, Hy2StreamOpenError> {
        let (mut send, mut recv) = conn.open_bi().await.map_err(|e| {
            Hy2StreamOpenError::Transport(OutboundError::HandshakeFailed(format!(
                "Hy2 open_bi: {e}"
            )))
        })?;
        let addr_str = target.to_host_port();
        let mut hdr = Vec::with_capacity(32 + addr_str.len());
        encode_quic_varint(HY2_TCP_STREAM_TYPE, &mut hdr)
            .map_err(|e| Hy2StreamOpenError::Transport(OutboundError::Io(e)))?;
        encode_quic_varint(addr_str.len() as u64, &mut hdr)
            .map_err(|e| Hy2StreamOpenError::Transport(OutboundError::Io(e)))?;
        hdr.extend_from_slice(addr_str.as_bytes());
        encode_quic_varint(4, &mut hdr)
            .map_err(|e| Hy2StreamOpenError::Transport(OutboundError::Io(e)))?;
        let mut pad = [0u8; 4];
        fill_random(&mut pad).map_err(|e| Hy2StreamOpenError::Transport(OutboundError::Io(e)))?;
        hdr.extend_from_slice(&pad);
        send.write_all(&hdr)
            .await
            .map_err(|e| Hy2StreamOpenError::Transport(OutboundError::Io(Error::other(e))))?;

        let mut status = [0u8; 1];
        recv.read_exact(&mut status).await.map_err(|e| {
            Hy2StreamOpenError::Transport(OutboundError::HandshakeFailed(format!(
                "Hy2 tcp status: {e}"
            )))
        })?;
        let msg_len_u64 = read_quic_varint(&mut recv)
            .await
            .map_err(|e| Hy2StreamOpenError::Transport(OutboundError::Io(e)))?;
        if msg_len_u64 > HY2_MAX_MSG_LEN as u64 {
            return Err(Hy2StreamOpenError::Transport(
                OutboundError::HandshakeFailed(format!(
                    "Hy2 tcp msg_len {msg_len_u64} exceeds cap {HY2_MAX_MSG_LEN}"
                )),
            ));
        }
        let msg_len = msg_len_u64 as usize;
        let mut msg = vec![0u8; msg_len];
        if msg_len > 0 {
            recv.read_exact(&mut msg).await.map_err(|e| {
                Hy2StreamOpenError::Transport(OutboundError::HandshakeFailed(e.to_string()))
            })?;
        }
        let pad_len_u64 = read_quic_varint(&mut recv)
            .await
            .map_err(|e| Hy2StreamOpenError::Transport(OutboundError::Io(e)))?;
        if pad_len_u64 > HY2_MAX_PAD_LEN as u64 {
            return Err(Hy2StreamOpenError::Transport(
                OutboundError::HandshakeFailed(format!(
                    "Hy2 tcp pad_len {pad_len_u64} exceeds cap {HY2_MAX_PAD_LEN}"
                )),
            ));
        }
        let pad_len = pad_len_u64 as usize;
        if pad_len > 0 {
            let mut p = vec![0u8; pad_len];
            recv.read_exact(&mut p).await.map_err(|e| {
                Hy2StreamOpenError::Transport(OutboundError::HandshakeFailed(e.to_string()))
            })?;
        }
        if status[0] != 0x00 {
            return Err(Hy2StreamOpenError::TargetRejected(
                OutboundError::HandshakeFailed(format!(
                    "Hy2 TCP connect error {}: {}",
                    status[0],
                    String::from_utf8_lossy(&msg)
                )),
            ));
        }
        Ok(Box::new(QuicBidiStream::new(send, recv)) as BoxedStream)
    }
}

impl Outbound for Hysteria2Outbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Hysteria2
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let (conn, was_reused) = self.get_or_connect_pooled().await?;
            match Self::open_tcp_stream_classified(&conn, target).await {
                Ok(stream) => Ok(stream),
                Err(Hy2StreamOpenError::TargetRejected(err)) => {
                    // Remote upstream refused TCP connect; keep the healthy QUIC tunnel intact.
                    Err(err)
                }
                Err(Hy2StreamOpenError::Transport(err)) => {
                    self.evict_pooled_conn_if_same(&conn);
                    if was_reused {
                        let (fresh_conn, _) = self.get_or_connect_pooled().await?;
                        Self::open_tcp_stream(&fresh_conn, target).await
                    } else {
                        Err(err)
                    }
                }
            }
        })
    }

    fn clear_session_pool(&self) -> usize {
        if let Ok(mut guard) = self.pool.lock()
            && let Some((_, conn)) = guard.take()
        {
            conn.close(0u32.into(), b"pool_reset");
            return 1;
        }
        0
    }
}
