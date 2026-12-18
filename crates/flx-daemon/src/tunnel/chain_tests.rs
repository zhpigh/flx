//! Zero-mock regression tests for `tunnel::chain` (Wave 72 P1-1):
//! - DNS SSRF blocking on `hops[1..]` and final target domains before dialing `hops[0]`
//! - Verified IP pinning forwarded to real SOCKS5 & HTTP CONNECT hops (never raw domain)
//! - Kill-switch enforcement on intermediate `hops[1..]`
//! - Post-pinning runtime loop rejection when a domain resolves to an earlier hop IP

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flx_core::{ControlPlane, Profile};
use flx_proto::BootstrapResolver;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpSocket, TcpStream, UdpSocket};
use tokio::task::JoinHandle;

use super::*;

struct RealHop {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
    targets: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

async fn spawn_udp_dns(answers: Vec<Ipv4Addr>) -> (SocketAddr, JoinHandle<()>) {
    let sock = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = sock.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut buf = [0u8; 512];
        while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
            if n < 12 {
                continue;
            }
            let mut resp = Vec::with_capacity(n + answers.len() * 16);
            resp.extend_from_slice(&buf[0..2]);
            resp.extend_from_slice(&[0x81, 0x80]);
            resp.extend_from_slice(&buf[4..6]);
            resp.extend_from_slice(&(answers.len() as u16).to_be_bytes());
            resp.extend_from_slice(&[0, 0, 0, 0]);
            resp.extend_from_slice(&buf[12..n]);
            for ip in &answers {
                resp.extend_from_slice(&[0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01]);
                resp.extend_from_slice(&60u32.to_be_bytes());
                resp.extend_from_slice(&[0x00, 0x04]);
                resp.extend_from_slice(&ip.octets());
            }
            let _ = sock.send_to(&resp, peer).await;
        }
    });
    (addr, task)
}

async fn spawn_echo() -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 || s.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (addr, task)
}

async fn spawn_socks5_hop(redirect_ip: Option<(Ipv4Addr, SocketAddr)>) -> RealHop {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let targets = Arc::new(Mutex::new(Vec::new()));
    let h_c = Arc::clone(&hits);
    let t_c = Arc::clone(&targets);
    let task = tokio::spawn(async move {
        while let Ok((mut cli, _)) = listener.accept().await {
            let h = Arc::clone(&h_c);
            let t = Arc::clone(&t_c);
            tokio::spawn(async move {
                h.fetch_add(1, Ordering::Relaxed);
                let mut greet = [0u8; 2];
                if cli.read_exact(&mut greet).await.is_err() || greet[0] != 0x05 {
                    return;
                }
                let mut m = vec![0u8; greet[1] as usize];
                if cli.read_exact(&mut m).await.is_err() {
                    return;
                }
                if cli.write_all(&[0x05, 0x00]).await.is_err() {
                    return;
                }
                let mut req = [0u8; 4];
                if cli.read_exact(&mut req).await.is_err() || req[1] != 0x01 {
                    return;
                }
                let (label, dial_str) = match req[3] {
                    0x01 => {
                        let mut ip = [0u8; 4];
                        let mut p = [0u8; 2];
                        if cli.read_exact(&mut ip).await.is_err()
                            || cli.read_exact(&mut p).await.is_err()
                        {
                            return;
                        }
                        let v4 = Ipv4Addr::from(ip);
                        let port = u16::from_be_bytes(p);
                        let s = SocketAddr::new(IpAddr::V4(v4), port).to_string();
                        let actual = match redirect_ip {
                            Some((from_v4, to_addr)) if v4 == from_v4 => to_addr.to_string(),
                            _ => s.clone(),
                        };
                        (format!("ipv4:{s}"), actual)
                    }
                    0x03 => {
                        let mut len = [0u8; 1];
                        if cli.read_exact(&mut len).await.is_err() {
                            return;
                        }
                        let mut dom = vec![0u8; len[0] as usize];
                        let mut p = [0u8; 2];
                        if cli.read_exact(&mut dom).await.is_err()
                            || cli.read_exact(&mut p).await.is_err()
                        {
                            return;
                        }
                        let s = format!(
                            "{}:{}",
                            String::from_utf8_lossy(&dom),
                            u16::from_be_bytes(p)
                        );
                        (format!("domain:{s}"), s)
                    }
                    _ => return,
                };
                t.lock().unwrap().push(label);
                let Ok(mut up) = TcpStream::connect(&dial_str).await else {
                    let _ = cli
                        .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                        .await;
                    return;
                };
                if cli
                    .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                    .await
                    .is_err()
                {
                    return;
                }
                let _ = copy_bidirectional(&mut cli, &mut up).await;
            });
        }
    });
    RealHop {
        addr,
        hits,
        targets,
        task,
    }
}

fn target_domain(host: &str, port: u16) -> ValidatedTunnelTarget {
    ValidatedTunnelTarget {
        host: host.to_string(),
        port,
        dial_ip: None,
        circle_peer_id: None,
    }
}

fn target_ip(ip: IpAddr, port: u16) -> ValidatedTunnelTarget {
    ValidatedTunnelTarget {
        host: ip.to_string(),
        port,
        dial_ip: Some(ip),
        circle_peer_id: None,
    }
}

#[tokio::test]
async fn tcp_socket_enables_kernel_so_keepalive_safely() {
    let sock = TcpSocket::new_v4().unwrap();
    sock.set_keepalive(true).unwrap();
    assert!(sock.keepalive().unwrap());

    let listener = bind_loopback_listener(true).unwrap();
    let addr = listener.local_addr().unwrap();
    assert!(addr.ip().is_loopback());

    let accept_task = tokio::spawn(async move { listener.accept().await.unwrap() });
    let client = connect_tcp_with_keepalive(addr, true).await.unwrap();
    let (server, _) = accept_task.await.unwrap();
    drop(client);
    drop(server);
}

#[tokio::test]
async fn p1_1_chain_blocks_ssrf_domain_in_hop1_and_final_target_before_dialing_hop0() {
    let rt = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(10),
    ));
    let hop0 = spawn_socks5_hop(None).await;
    let (priv_dns, dns_task1) = spawn_udp_dns(vec![Ipv4Addr::new(10, 0, 0, 1)]).await;
    let (lb_dns, dns_task2) = spawn_udp_dns(vec![Ipv4Addr::LOCALHOST]).await;
    let priv_resolver = BootstrapResolver::with_servers(vec![priv_dns]);
    let lb_resolver = BootstrapResolver::with_servers(vec![lb_dns]);

    // 1. hops[1] domain resolves to RFC1918 10.0.0.1 -> blocked BEFORE touching hop0.
    let hops = vec![
        ValidatedHop {
            target: target_ip(IpAddr::V4(Ipv4Addr::LOCALHOST), hop0.addr.port()),
            protocol: HopProtocol::Socks5,
        },
        ValidatedHop {
            target: target_domain("hop2-private.invalid", 1080),
            protocol: HopProtocol::Socks5,
        },
    ];
    let final_ok = target_ip(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10)), 443);
    let err = dial_tunnel_upstream_with_resolver(
        &rt,
        &DialTunnelSpec {
            via: &TunnelVia::Direct,
            target: &final_ok,
            hops: &hops,
            allow_loopback: false,
            allow_loopback_hops: true,
            enable_keepalive: false,
        },
        &priv_resolver,
    )
    .await
    .err()
    .expect("hops[1] private DNS must fail closed");
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
    assert_eq!(hop0.hits.load(Ordering::Relaxed), 0);

    // 2. Final target domain resolves to RFC1918 10.0.0.1 -> blocked BEFORE touching hop0.
    let single_hop = vec![hops[0].clone()];
    let final_priv = target_domain("target-private.invalid", 5432);
    let err2 = dial_tunnel_upstream_with_resolver(
        &rt,
        &DialTunnelSpec {
            via: &TunnelVia::Direct,
            target: &final_priv,
            hops: &single_hop,
            allow_loopback: false,
            allow_loopback_hops: true,
            enable_keepalive: false,
        },
        &priv_resolver,
    )
    .await
    .err()
    .expect("final target private DNS must fail closed");
    assert_eq!(err2.kind(), ErrorKind::PermissionDenied);
    assert_eq!(hop0.hits.load(Ordering::Relaxed), 0);

    // 3. Final target domain resolves to 127.0.0.1 with allow_loopback=false -> blocked.
    let final_lb = target_domain("target-loopback.invalid", 5432);
    let err3 = dial_tunnel_upstream_with_resolver(
        &rt,
        &DialTunnelSpec {
            via: &TunnelVia::Direct,
            target: &final_lb,
            hops: &single_hop,
            allow_loopback: false,
            allow_loopback_hops: true,
            enable_keepalive: false,
        },
        &lb_resolver,
    )
    .await
    .err()
    .expect("final target loopback DNS must fail closed when allow_loopback=false");
    assert_eq!(err3.kind(), ErrorKind::PermissionDenied);
    assert_eq!(hop0.hits.load(Ordering::Relaxed), 0);

    hop0.task.abort();
    dns_task1.abort();
    dns_task2.abort();
}

#[tokio::test]
async fn p1_1_chain_pins_resolved_ip_and_rejects_runtime_loop_and_enforces_hop1_kill_switch() {
    let rt = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(10),
    ));
    let (echo_addr, echo_task) = spawn_echo().await;
    let pinned_pub = Ipv4Addr::new(198, 51, 100, 42);
    let hop0 = spawn_socks5_hop(Some((pinned_pub, echo_addr))).await;
    let (pub_dns, dns_task) = spawn_udp_dns(vec![pinned_pub]).await;
    let pub_resolver = BootstrapResolver::with_servers(vec![pub_dns]);

    // 1. Positive IP pinning: domain resolves to public 198.51.100.42 and SOCKS5 hop gets ATYP 0x01.
    let hops = vec![ValidatedHop {
        target: target_ip(IpAddr::V4(Ipv4Addr::LOCALHOST), hop0.addr.port()),
        protocol: HopProtocol::Socks5,
    }];
    let target = target_domain("pinned-echo.test.invalid", echo_addr.port());
    let mut stream = dial_tunnel_upstream_with_resolver(
        &rt,
        &DialTunnelSpec {
            via: &TunnelVia::Direct,
            target: &target,
            hops: &hops,
            allow_loopback: false,
            allow_loopback_hops: true,
            enable_keepalive: false,
        },
        &pub_resolver,
    )
    .await
    .expect("pinned domain dial through SOCKS5 hop must succeed");
    stream.write_all(b"pinned-ok").await.unwrap();
    let mut got = [0u8; 9];
    stream.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"pinned-ok");
    drop(stream);
    assert_eq!(
        hop0.targets.lock().unwrap().as_slice(),
        &[format!("ipv4:{pinned_pub}:{}", echo_addr.port())]
    );

    // 2. Runtime resolved loop: final target domain resolves to hops[1] IP + same port -> rejected.
    let loop_hops = vec![
        hops[0].clone(),
        ValidatedHop {
            target: target_ip(IpAddr::V4(pinned_pub), 1080),
            protocol: HopProtocol::Socks5,
        },
    ];
    let loop_target = target_domain("loop-to-hop1.test.invalid", 1080);
    let loop_err = dial_tunnel_upstream_with_resolver(
        &rt,
        &DialTunnelSpec {
            via: &TunnelVia::Direct,
            target: &loop_target,
            hops: &loop_hops,
            allow_loopback: false,
            allow_loopback_hops: true,
            enable_keepalive: false,
        },
        &pub_resolver,
    )
    .await
    .err()
    .expect("resolved loop back to hops[1] must be rejected");
    assert_eq!(loop_err.kind(), ErrorKind::InvalidInput);
    assert_eq!(hop0.hits.load(Ordering::Relaxed), 1);

    // 3. Kill-switch enforced on hops[1..]: hop0 & target are pinned, hops[1] is unpinned -> blocked.
    rt.kill_switch.set_armed(true);
    rt.kill_switch.set_tunnel_healthy(false);
    let ks_hops = vec![
        ValidatedHop {
            target: target_ip(IpAddr::V4(Ipv4Addr::LOCALHOST), hop0.addr.port()),
            protocol: HopProtocol::Socks5,
        },
        ValidatedHop {
            target: target_ip(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 2)), 1080),
            protocol: HopProtocol::Socks5,
        },
    ];
    let pinned_target = target_domain("api.openai.com", 443);
    let ks_err = dial_tunnel_upstream_with_resolver(
        &rt,
        &DialTunnelSpec {
            via: &TunnelVia::Direct,
            target: &pinned_target,
            hops: &ks_hops,
            allow_loopback: false,
            allow_loopback_hops: false,
            enable_keepalive: false,
        },
        &pub_resolver,
    )
    .await
    .err()
    .expect("kill-switch must block unpinned hops[1]");
    assert_eq!(ks_err.kind(), ErrorKind::PermissionDenied);
    assert_eq!(hop0.hits.load(Ordering::Relaxed), 1);

    hop0.task.abort();
    echo_task.abort();
    dns_task.abort();
}
