use std::io::{Error, ErrorKind};
use std::net::SocketAddr;

use flx_core::TargetAddr;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::addr::fill_random;
use crate::transport::accept_ws_server;
use crate::vless::{VLESS_VERSION, VlessCommand, read_vless_request};

/// XTLS-Vision flow control command byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VisionCommand {
    Continue = 0x00,
    End = 0x01,
    Direct = 0x02,
}

/// XTLS-Vision padding frame (`[cmd(1B) | content_len(u16 be) | padding_len(u16 be) | content | padding]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisionFrame {
    pub command: VisionCommand,
    pub content: Vec<u8>,
    pub padding_len: u16,
}

impl VisionFrame {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let content_len = u16::try_from(self.content.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "Vision content exceeds 65535"))?;
        let mut out = Vec::with_capacity(5 + self.content.len() + self.padding_len as usize);
        out.push(self.command as u8);
        out.extend_from_slice(&content_len.to_be_bytes());
        out.extend_from_slice(&self.padding_len.to_be_bytes());
        out.extend_from_slice(&self.content);
        if self.padding_len > 0 {
            let start = out.len();
            out.resize(start + self.padding_len as usize, 0);
            fill_random(&mut out[start..])?;
        }
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<(Self, usize), Error> {
        if buf.len() < 5 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated XTLS-Vision frame header",
            ));
        }
        let command = match buf[0] {
            0x00 => VisionCommand::Continue,
            0x01 => VisionCommand::End,
            0x02 => VisionCommand::Direct,
            other => {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!("invalid Vision command 0x{other:02x}"),
                ));
            }
        };
        let content_len = u16::from_be_bytes([buf[1], buf[2]]) as usize;
        let padding_len = u16::from_be_bytes([buf[3], buf[4]]);
        let total = 5 + content_len + padding_len as usize;
        if buf.len() < total {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated XTLS-Vision frame payload",
            ));
        }
        Ok((
            Self {
                command,
                content: buf[5..5 + content_len].to_vec(),
                padding_len,
            },
            total,
        ))
    }
}

/// Real local VLESS server supporting raw TCP or WebSocket transport for loopback E2E testing.
#[derive(Debug)]
pub struct VlessServer {
    pub listen_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl VlessServer {
    pub async fn bind(
        bind_addr: SocketAddr,
        expected_uuid: [u8; 16],
        use_ws: bool,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        if let Ok((tcp, _)) = res {
                            tokio::spawn(async move {
                                if use_ws {
                                    if let Ok((ws, _path)) = accept_ws_server(tcp).await {
                                        let _ = handle_vless_stream(ws, expected_uuid).await;
                                    }
                                } else {
                                    let _ = handle_vless_stream(tcp, expected_uuid).await;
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

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}

async fn handle_vless_stream<S>(mut stream: S, expected_uuid: [u8; 16]) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (uuid, _addons, cmd, target) = read_vless_request(&mut stream).await?;
    if uuid != expected_uuid {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "VLESS UUID mismatch",
        ));
    }
    if cmd != VlessCommand::Tcp {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "only VLESS TCP relay supported",
        ));
    }
    let mut upstream = match target {
        TargetAddr::Socket(sa) => TcpStream::connect(sa).await?,
        TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await?,
    };
    stream.write_all(&[VLESS_VERSION, 0x00]).await?;
    stream.flush().await?;
    let _ = copy_bidirectional(&mut stream, &mut upstream).await;
    Ok(())
}
