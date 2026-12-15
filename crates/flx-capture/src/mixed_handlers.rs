use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use flx_core::config::uri::split_host_port;
use flx_core::dns::sniffer::{SniffResult, sniff_protocol};
use flx_core::outbound::BoxedStream;
use flx_core::{RouteQuery, TargetAddr};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::TcpStream;
use tokio::sync::RwLock;

use crate::killswitch::KillSwitch;
use crate::mixed::MixedRoutingState;
use crate::mixed_route::{dial_candidates, resolve_route_plan};
use crate::tracker::ConnectionTracker;
use crate::traffic::TrafficTracker;

pub(crate) async fn handle_mixed_client(
    client: TcpStream,
    peer_addr: SocketAddr,
    state: Arc<RwLock<MixedRoutingState>>,
    tracker: ConnectionTracker,
    traffic: TrafficTracker,
    kill_switch: KillSwitch,
) -> std::io::Result<()> {
    let mut peek = [0u8; 1];
    let n = client.peek(&mut peek).await?;
    if n == 0 {
        return Ok(());
    }
    if peek[0] == 0x05 {
        handle_socks5(client, peer_addr, state, tracker, traffic, kill_switch).await
    } else {
        handle_http(client, peer_addr, state, tracker, traffic, kill_switch).await
    }
}

async fn handle_socks5(
    mut client: TcpStream,
    peer_addr: SocketAddr,
    state: Arc<RwLock<MixedRoutingState>>,
    tracker: ConnectionTracker,
    traffic: TrafficTracker,
    kill_switch: KillSwitch,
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
            let mut dom = vec![0u8; len[0] as usize];
            let mut port = [0u8; 2];
            client.read_exact(&mut dom).await?;
            client.read_exact(&mut port).await?;
            TargetAddr::Domain(
                String::from_utf8_lossy(&dom).into_owned(),
                u16::from_be_bytes(port),
            )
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

    let Some(plan) = resolve_route_plan(&state, &kill_switch, peer_addr, &target, None, None).await
    else {
        let _ = client
            .write_all(&[0x05, 0x02, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await;
        return Ok(());
    };

    let (actual_outbound, outbound_protocol, mut upstream) = match dial_candidates(&plan).await {
        Ok(triple) => triple,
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
    let meta = RelayMeta {
        target: plan.resolved_target.to_string(),
        protocol: "socks5",
        policy_outbound: plan.policy_outbound,
        actual_outbound,
        outbound_protocol,
        rule_match: plan.rule_match,
        initial_up_bytes: 0,
    };
    relay_tracked(
        &mut client,
        &mut upstream,
        &tracker,
        &traffic,
        plan.query,
        meta,
    )
    .await;
    Ok(())
}

async fn handle_http(
    mut client: TcpStream,
    peer_addr: SocketAddr,
    state: Arc<RwLock<MixedRoutingState>>,
    tracker: ConnectionTracker,
    traffic: TrafficTracker,
    kill_switch: KillSwitch,
) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    while buf.len() < 16_384 {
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

    let sniffed = match sniff_protocol(&buf) {
        SniffResult::Http { host } => Some(host),
        SniffResult::Tls { sni } => Some(sni),
        _ => None,
    };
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
        let Some(plan) =
            resolve_route_plan(&state, &kill_switch, peer_addr, &target, None, None).await
        else {
            let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await;
            return Ok(());
        };
        let (actual_outbound, outbound_protocol, mut upstream) = match dial_candidates(&plan).await
        {
            Ok(triple) => triple,
            Err(_) => {
                let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                return Ok(());
            }
        };
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        let meta = RelayMeta {
            target: plan.resolved_target.to_string(),
            protocol: "http_connect",
            policy_outbound: plan.policy_outbound,
            actual_outbound,
            outbound_protocol,
            rule_match: plan.rule_match,
            initial_up_bytes: 0,
        };
        relay_tracked(
            &mut client,
            &mut upstream,
            &tracker,
            &traffic,
            plan.query,
            meta,
        )
        .await;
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
        let Some(plan) = resolve_route_plan(
            &state,
            &kill_switch,
            peer_addr,
            &target,
            sniffed,
            Some(path.to_string()),
        )
        .await
        else {
            let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await;
            return Ok(());
        };
        let (actual_outbound, outbound_protocol, mut upstream) = match dial_candidates(&plan).await
        {
            Ok(triple) => triple,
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
        let meta = RelayMeta {
            target: plan.resolved_target.to_string(),
            protocol: "http",
            policy_outbound: plan.policy_outbound,
            actual_outbound,
            outbound_protocol,
            rule_match: plan.rule_match,
            initial_up_bytes: rebuilt.len() as u64,
        };
        relay_tracked(
            &mut client,
            &mut upstream,
            &tracker,
            &traffic,
            plan.query,
            meta,
        )
        .await;
    }
    Ok(())
}

struct RelayMeta {
    target: String,
    protocol: &'static str,
    policy_outbound: String,
    actual_outbound: String,
    outbound_protocol: String,
    rule_match: String,
    initial_up_bytes: u64,
}

async fn relay_tracked(
    client: &mut TcpStream,
    upstream: &mut BoxedStream,
    tracker: &ConnectionTracker,
    traffic: &TrafficTracker,
    query: RouteQuery,
    meta: RelayMeta,
) {
    let (conn_id, cancel_rx) = tracker.register(query, meta.policy_outbound);
    let tconn = traffic.begin_connection_with_protocol(
        meta.target,
        meta.protocol,
        meta.actual_outbound,
        meta.outbound_protocol,
        meta.rule_match,
    );
    tconn.add_up(meta.initial_up_bytes);
    let mut counted_client = tconn.wrap_client(client);
    tokio::select! {
        _ = cancel_rx => {
            let _ = counted_client.shutdown().await;
            let _ = upstream.shutdown().await;
        }
        _ = copy_bidirectional(&mut counted_client, upstream) => {}
    }
    drop(tconn);
    tracker.unregister(&conn_id);
}
