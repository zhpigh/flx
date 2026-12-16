use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{RwLock, watch};
use tokio::task::JoinHandle;

use crate::config::uri::split_host_port;
use crate::outbound::{Outbound, TargetAddr};
use crate::plane::{ClientPlane, PlaneContext, QosClass, TrustLevel};

const MAX_ISOLATED_PROXY_TTL_SECS: u64 = 86_400;

/// Public descriptor for an active AI-isolated local proxy port (`127.0.0.1:0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsolatedProxyInfo {
    pub proxy_id: String,
    pub listen_addr: String,
    pub outbound: String,
    pub actor_id: String,
    pub reason: String,
    pub expires_at_ms: u64,
    #[serde(default)]
    pub client_plane: ClientPlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qos_class: Option<QosClass>,
    #[serde(default)]
    pub trust: TrustLevel,
}

#[derive(Debug)]
struct ActiveProxyEntry {
    info: IsolatedProxyInfo,
    shutdown_tx: Option<watch::Sender<bool>>,
    join: Option<JoinHandle<()>>,
}

/// Manages TTL-scoped isolated local proxy listeners bound to `127.0.0.1:0`
/// without mutating global routing tables.
#[derive(Debug, Default, Clone)]
pub struct IsolatedProxyManager {
    entries: Arc<RwLock<BTreeMap<String, ActiveProxyEntry>>>,
}

impl IsolatedProxyManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Spawn a real `127.0.0.1:0` proxy supporting HTTP CONNECT, plain HTTP proxy, and SOCKS5.
    pub async fn create(
        &self,
        proxy_id: String,
        outbound: Arc<dyn Outbound>,
        actor_id: String,
        reason: String,
        ttl: Duration,
    ) -> Result<IsolatedProxyInfo, std::io::Error> {
        self.create_with_context(
            proxy_id,
            outbound,
            actor_id,
            reason,
            ttl,
            &PlaneContext::default(),
        )
        .await
    }

    /// Spawn an isolated proxy carrying five-plane `client_plane` / `qos_class` / `trust` metadata.
    pub async fn create_with_context(
        &self,
        proxy_id: String,
        outbound: Arc<dyn Outbound>,
        actor_id: String,
        reason: String,
        ttl: Duration,
        ctx: &PlaneContext,
    ) -> Result<IsolatedProxyInfo, std::io::Error> {
        if ttl.is_zero() || ttl > Duration::from_secs(MAX_ISOLATED_PROXY_TTL_SECS) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "ttl must be > 0 and <= 86400 seconds",
            ));
        }

        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let local_addr = listener.local_addr()?;
        let now_ms = unix_now_ms();
        let ttl_ms = u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX);
        let expires_at_ms = now_ms.saturating_add(ttl_ms);

        let info = IsolatedProxyInfo {
            proxy_id: proxy_id.clone(),
            listen_addr: local_addr.to_string(),
            outbound: outbound.name().to_string(),
            actor_id,
            reason,
            expires_at_ms,
            client_plane: ctx.client_plane,
            qos_class: ctx.qos_class,
            trust: ctx.trust,
        };

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let shutdown_tx_bg = shutdown_tx.clone();
        let entries_ref = Arc::clone(&self.entries);
        let id_clone = proxy_id.clone();
        let join = tokio::spawn(async move {
            let sleep = tokio::time::sleep(ttl);
            tokio::pin!(sleep);
            loop {
                tokio::select! {
                    _ = &mut sleep => { let _ = shutdown_tx_bg.send(true); break; }
                    _ = shutdown_rx.changed() => { if *shutdown_rx.borrow() { break; } }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else { break };
                        let out_clone = Arc::clone(&outbound);
                        let conn_rx = shutdown_rx.clone();
                        tokio::spawn(run_isolated_client(stream, out_clone, conn_rx));
                    }
                }
            }
            drop(listener);
            entries_ref.write().await.remove(&id_clone);
        });

        {
            let mut guard = self.entries.write().await;
            guard.insert(
                proxy_id,
                ActiveProxyEntry {
                    info: info.clone(),
                    shutdown_tx: Some(shutdown_tx),
                    join: Some(join),
                },
            );
        }

        Ok(info)
    }

    /// List all currently active isolated proxy listeners.
    pub async fn list(&self) -> Vec<IsolatedProxyInfo> {
        let guard = self.entries.read().await;
        guard.values().map(|e| e.info.clone()).collect()
    }

    /// Revoke and deterministically await listener release for an isolated proxy.
    pub async fn revoke(&self, proxy_id: &str) -> bool {
        self.revoke_for_actor(proxy_id, None).await
    }

    /// Revoke an isolated proxy with optional `owner_actor` enforcement (RSI #21).
    /// When `owner_actor` is `Some(actor)`, foreign-owned entries are left untouched and `false`
    /// is returned identically to non-existent entries (zero cross-tenant existence oracle).
    pub async fn revoke_for_actor(&self, proxy_id: &str, owner_actor: Option<&str>) -> bool {
        let removed = {
            let mut guard = self.entries.write().await;
            let allowed = guard.get(proxy_id).is_some_and(|entry| {
                owner_actor.is_none_or(|expected| entry.info.actor_id == expected)
            });
            if allowed {
                guard.remove(proxy_id)
            } else {
                None
            }
        };
        if let Some(mut entry) = removed {
            if let Some(tx) = entry.shutdown_tx.take() {
                let _ = tx.send(true);
            }
            if let Some(join) = entry.join.take() {
                let _ = join.await;
            }
            true
        } else {
            false
        }
    }

    /// Gracefully stop all active isolated proxies and await deterministic socket release.
    pub async fn shutdown_all(&self) -> usize {
        let entries = {
            let mut guard = self.entries.write().await;
            std::mem::take(&mut *guard)
        };
        let count = entries.len();
        for (_, mut entry) in entries {
            if let Some(tx) = entry.shutdown_tx.take() {
                let _ = tx.send(true);
            }
            if let Some(join) = entry.join.take() {
                let _ = join.await;
            }
        }
        count
    }
}

async fn run_isolated_client(
    client: TcpStream,
    outbound: Arc<dyn Outbound>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    if *shutdown_rx.borrow() {
        return;
    }
    tokio::select! {
        _ = shutdown_rx.changed() => {}
        _ = handle_client(client, outbound) => {}
    }
}

async fn handle_client(client: TcpStream, outbound: Arc<dyn Outbound>) -> std::io::Result<()> {
    let mut peek_buf = [0u8; 1];
    let n = client.peek(&mut peek_buf).await?;
    if n == 0 {
        return Ok(());
    }
    if peek_buf[0] == 0x05 {
        handle_socks5(client, outbound).await
    } else {
        handle_http(client, outbound).await
    }
}

async fn handle_socks5(mut client: TcpStream, outbound: Arc<dyn Outbound>) -> std::io::Result<()> {
    let mut hdr = [0u8; 2];
    client.read_exact(&mut hdr).await?;
    if hdr[0] != 0x05 {
        return Ok(());
    }
    let mut methods = vec![0u8; hdr[1] as usize];
    client.read_exact(&mut methods).await?;
    // Reply: no authentication required
    client.write_all(&[0x05, 0x00]).await?;

    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 0x05 || req[1] != 0x01 {
        let _ = client
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await;
        return Ok(());
    }

    let target = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            let mut port = [0u8; 2];
            client.read_exact(&mut ip).await?;
            client.read_exact(&mut port).await?;
            TargetAddr::Socket(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::from(ip)),
                u16::from_be_bytes(port),
            ))
        }
        0x03 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len).await?;
            let mut domain = vec![0u8; len[0] as usize];
            let mut port = [0u8; 2];
            client.read_exact(&mut domain).await?;
            client.read_exact(&mut port).await?;
            let host = String::from_utf8_lossy(&domain).into_owned();
            TargetAddr::Domain(host, u16::from_be_bytes(port))
        }
        0x04 => {
            let mut ip = [0u8; 16];
            let mut port = [0u8; 2];
            client.read_exact(&mut ip).await?;
            client.read_exact(&mut port).await?;
            TargetAddr::Socket(SocketAddr::new(
                IpAddr::V6(Ipv6Addr::from(ip)),
                u16::from_be_bytes(port),
            ))
        }
        _ => {
            let _ = client
                .write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Ok(());
        }
    };

    let mut upstream = match outbound.connect(&target).await {
        Ok(s) => s,
        Err(_) => {
            let _ = client
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Ok(());
        }
    };

    client
        .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;
    let _ = copy_bidirectional(&mut client, &mut upstream).await;
    Ok(())
}

async fn handle_http(mut client: TcpStream, outbound: Arc<dyn Outbound>) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    while buf.len() < 16384 {
        let n = client.read(&mut byte).await?;
        if n == 0 {
            return Ok(());
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !buf.ends_with(b"\r\n\r\n") {
        let _ = client
            .write_all(b"HTTP/1.1 431 Request Header Fields Too Large\r\n\r\n")
            .await;
        return Ok(());
    }

    let head = String::from_utf8_lossy(&buf);
    let mut lines = head.lines();
    let Some(req_line) = lines.next() else {
        return Ok(());
    };
    let mut parts = req_line.split_whitespace();
    let (Some(method), Some(uri), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Ok(());
    };

    if method.eq_ignore_ascii_case("CONNECT") {
        let Ok((host, port)) = split_host_port(uri, 443) else {
            let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
            return Ok(());
        };
        let target = TargetAddr::Domain(host, port);
        let mut upstream = match outbound.connect(&target).await {
            Ok(s) => s,
            Err(_) => {
                let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                return Ok(());
            }
        };
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        let _ = copy_bidirectional(&mut client, &mut upstream).await;
    } else {
        // Plain HTTP proxy request (e.g., GET http://host:port/path HTTP/1.1)
        let stripped = uri.strip_prefix("http://").unwrap_or(uri);
        let (authority, path) = match stripped.find('/') {
            Some(idx) => (&stripped[..idx], &stripped[idx..]),
            None => (stripped, "/"),
        };
        let Ok((host, port)) = split_host_port(authority, 80) else {
            let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
            return Ok(());
        };
        let target = TargetAddr::Domain(host, port);
        let mut upstream = match outbound.connect(&target).await {
            Ok(s) => s,
            Err(_) => {
                let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                return Ok(());
            }
        };

        let mut rebuilt = format!("{method} {path} {version}\r\n");
        for line in lines {
            if !line.is_empty() && !line.to_ascii_lowercase().starts_with("proxy-connection:") {
                rebuilt.push_str(line);
                rebuilt.push_str("\r\n");
            }
        }
        rebuilt.push_str("\r\n");
        upstream.write_all(rebuilt.as_bytes()).await?;
        let _ = copy_bidirectional(&mut client, &mut upstream).await;
    }
    Ok(())
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
