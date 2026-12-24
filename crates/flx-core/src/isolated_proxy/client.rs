//! Client protocol handlers (SOCKS5, HTTP CONNECT, plain HTTP proxy) for `IsolatedProxyManager`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;

use crate::config::uri::split_host_port;
use crate::isolated_proxy::hook::{ProxyConnHook, ProxyConnMeta, relay_with_optional_hook};
use crate::outbound::{Outbound, TargetAddr};

pub(super) async fn run_isolated_client(
    client: TcpStream,
    outbound: Arc<dyn Outbound>,
    proxy_id: String,
    hook: Option<Arc<dyn ProxyConnHook>>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    if *shutdown_rx.borrow() {
        return;
    }
    tokio::select! {
        _ = shutdown_rx.changed() => {}
        _ = handle_client(client, outbound, proxy_id, hook) => {}
    }
}

async fn handle_client(
    client: TcpStream,
    outbound: Arc<dyn Outbound>,
    proxy_id: String,
    hook: Option<Arc<dyn ProxyConnHook>>,
) -> std::io::Result<()> {
    let mut peek_buf = [0u8; 1];
    if client.peek(&mut peek_buf).await? == 0 {
        return Ok(());
    }
    if peek_buf[0] == 0x05 {
        handle_socks5(client, outbound, &proxy_id, hook.as_ref()).await
    } else {
        handle_http(client, outbound, &proxy_id, hook.as_ref()).await
    }
}

async fn handle_socks5(
    mut client: TcpStream,
    outbound: Arc<dyn Outbound>,
    proxy_id: &str,
    hook: Option<&Arc<dyn ProxyConnHook>>,
) -> std::io::Result<()> {
    let mut hdr = [0u8; 2];
    client.read_exact(&mut hdr).await?;
    if hdr[0] != 0x05 {
        return Ok(());
    }
    let mut methods = vec![0u8; hdr[1] as usize];
    client.read_exact(&mut methods).await?;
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
    let meta = ProxyConnMeta::from_target(
        &target,
        "ISOLATED_PROXY",
        format!("socks5:{proxy_id}"),
        outbound.name(),
    );
    relay_with_optional_hook(&mut client, &mut upstream, hook, meta, 0).await;
    Ok(())
}

async fn handle_http(
    mut client: TcpStream,
    outbound: Arc<dyn Outbound>,
    proxy_id: &str,
    hook: Option<&Arc<dyn ProxyConnHook>>,
) -> std::io::Result<()> {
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
        let meta = ProxyConnMeta::from_target(
            &target,
            "ISOLATED_PROXY",
            format!("http_connect:{proxy_id}"),
            outbound.name(),
        );
        relay_with_optional_hook(&mut client, &mut upstream, hook, meta, 0).await;
    } else {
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
        let meta = ProxyConnMeta::from_target(
            &target,
            "ISOLATED_PROXY",
            format!("http:{proxy_id}"),
            outbound.name(),
        );
        relay_with_optional_hook(&mut client, &mut upstream, hook, meta, rebuilt.len() as u64)
            .await;
    }
    Ok(())
}
