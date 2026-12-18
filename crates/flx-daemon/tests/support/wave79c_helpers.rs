//! Zero-mock helpers for Wave 79C daemon wiring E2E tests.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{
    Actor, OutboundError, OutboundGroupSpec, OutboundGroupStrategy, TargetAddr, Transport,
};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_mesh::{PERSONAL_CIRCLE_ID, VpnSharePolicy};
use flx_proto::transport::DNS_TYPE_A;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

pub fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = PathBuf::from(format!(
        "/tmp/flx-w79c-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = tmp_dir(tag);
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

pub async fn spawn_live_tcp() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { while let Ok((_s, _)) = listener.accept().await {} });
    addr
}

pub async fn closed_loopback_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

pub async fn spawn_http_sub(initial: String) -> (SocketAddr, Arc<Mutex<String>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let body = Arc::new(Mutex::new(initial));
    let shared = Arc::clone(&body);
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let b = shared.lock().unwrap().clone();
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    b.len(),
                    b
                );
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, body)
}

#[derive(Debug)]
pub struct BlackholeTransport;

impl Transport for BlackholeTransport {
    fn dial<'a>(
        &'a self,
        _addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async {
            std::future::pending::<()>().await;
            unreachable!()
        })
    }
}

pub async fn spawn_single_a_dns(ip: Ipv4Addr) -> SocketAddr {
    let sock = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
            if n < 16 {
                continue;
            }
            let qtype = u16::from_be_bytes([buf[n - 4], buf[n - 3]]);
            let mut resp = Vec::with_capacity(n + 20);
            resp.extend_from_slice(&buf[0..2]);
            resp.extend_from_slice(&0x8180u16.to_be_bytes());
            resp.extend_from_slice(&1u16.to_be_bytes());
            resp.extend_from_slice(&(u16::from(qtype == DNS_TYPE_A)).to_be_bytes());
            resp.extend_from_slice(&0u16.to_be_bytes());
            resp.extend_from_slice(&0u16.to_be_bytes());
            resp.extend_from_slice(&buf[12..n]);
            if qtype == DNS_TYPE_A {
                resp.extend_from_slice(&[0xc0, 0x0c]);
                resp.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
                resp.extend_from_slice(&1u16.to_be_bytes());
                resp.extend_from_slice(&60u32.to_be_bytes());
                resp.extend_from_slice(&4u16.to_be_bytes());
                resp.extend_from_slice(&ip.octets());
            }
            let _ = sock.send_to(&resp, peer).await;
        }
    });
    addr
}

pub async fn seed_personal_and_work_circles(handle: &DaemonHandle, owner: &Actor) {
    {
        let mut groups = handle.runtime.wave31.groups.write().await;
        groups
            .upsert_group(OutboundGroupSpec {
                group_id: "ai-line".into(),
                name: "AI Line".into(),
                enabled: true,
                node_ids: vec!["direct".into()],
                strategy: OutboundGroupStrategy::Fastest,
                outage_policy: flx_core::OutagePolicy::StrictHold,
                bindings: Vec::new(),
            })
            .unwrap();
    }
    let mut circles = handle.runtime.wave31.circles.write().await;
    circles.create_circle("work", "Work Circle", owner).unwrap();
    let pol = VpnSharePolicy::ExitOnly {
        target_group_id: "ai-line".into(),
    };
    circles
        .set_vpn_share_policy(PERSONAL_CIRCLE_ID, pol.clone(), owner)
        .unwrap();
    circles.set_vpn_share_policy("work", pol, owner).unwrap();
    for (cid, pid, name) in [
        (PERSONAL_CIRCLE_ID, "p-phone", "phone"),
        (PERSONAL_CIRCLE_ID, "p-exit-1", "mac-primary"),
        (PERSONAL_CIRCLE_ID, "p-exit-2", "mac-backup"),
        ("work", "w-client", "work-laptop"),
        ("work", "w-exit-1", "work-gateway"),
    ] {
        circles.add_peer(cid, pid, name, owner).unwrap();
    }
}
