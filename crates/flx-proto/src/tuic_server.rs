use std::io::{Error, ErrorKind};
use std::net::SocketAddr;

use bytes::Bytes;
use flx_core::{OutboundError, TargetAddr};
use quinn::{Connection, Endpoint};
use tokio::io::copy_bidirectional;
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::quic_util::{QuicBidiStream, build_quic_server_config};
use crate::tuic::{
    TUIC_CMD_AUTHENTICATE, TUIC_CMD_CONNECT, TUIC_VERSION, TuicUdpPacket, derive_tuic_token,
    read_tuic_addr,
};

/// Real local TUIC v5 QUIC server (`quinn::Endpoint`) supporting Authenticate, Connect & UDP Packets.
#[derive(Debug)]
pub struct TuicServer {
    pub listen_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl TuicServer {
    pub async fn bind(
        bind_addr: SocketAddr,
        expected_uuid: [u8; 16],
        password: impl Into<String>,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Self, OutboundError> {
        let server_cfg = build_quic_server_config(cert_der, key_der, vec![b"tuic".to_vec()])?;
        let endpoint = Endpoint::server(server_cfg, bind_addr)?;
        let listen_addr = endpoint.local_addr()?;
        let expected_token = derive_tuic_token(&expected_uuid, &password.into());
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    incoming = endpoint.accept() => {
                        let Some(inc) = incoming else { break; };
                        tokio::spawn(async move {
                            if let Ok(conn) = inc.await {
                                let _ = handle_tuic_conn(conn, expected_uuid, expected_token).await;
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

async fn handle_tuic_conn(
    conn: Connection,
    expected_uuid: [u8; 16],
    expected_token: [u8; 32],
) -> std::io::Result<()> {
    let mut auth_uni = conn.accept_uni().await.map_err(Error::other)?;
    let mut auth_buf = [0u8; 50];
    auth_uni
        .read_exact(&mut auth_buf)
        .await
        .map_err(Error::other)?;
    if auth_buf[0] != TUIC_VERSION
        || auth_buf[1] != TUIC_CMD_AUTHENTICATE
        || auth_buf[2..18] != expected_uuid
        || auth_buf[18..50] != expected_token
    {
        conn.close(1u32.into(), b"auth_failed");
        return Err(Error::new(ErrorKind::PermissionDenied, "TUIC auth failed"));
    }

    let dgram_conn = conn.clone();
    tokio::spawn(async move {
        while let Ok(raw) = dgram_conn.read_datagram().await {
            if let Ok(pkt) = TuicUdpPacket::decode(&raw)
                && let Ok(encoded) = pkt.encode()
            {
                let _ = dgram_conn.send_datagram(Bytes::from(encoded));
            }
        }
    });

    while let Ok((send, mut recv)) = conn.accept_bi().await {
        tokio::spawn(async move {
            let mut head = [0u8; 2];
            if recv.read_exact(&mut head).await.is_err() {
                return;
            }
            if head[0] != TUIC_VERSION || head[1] != TUIC_CMD_CONNECT {
                return;
            }
            let Ok(target) = read_tuic_addr(&mut recv).await else {
                return;
            };
            let upstream = match target {
                TargetAddr::Socket(sa) => TcpStream::connect(sa).await,
                TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await,
            };
            if let Ok(mut up) = upstream {
                let mut bidi = QuicBidiStream::new(send, recv);
                let _ = copy_bidirectional(&mut bidi, &mut up).await;
            }
        });
    }
    Ok(())
}
