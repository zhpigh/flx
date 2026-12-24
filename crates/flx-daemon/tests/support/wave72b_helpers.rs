//! Real TCP echo, RFC 1928 SOCKS5 hop, HTTP CONNECT hop, and daemon helpers for Wave 72B E2E.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::link_core::{
    LinkCoreClient, TransferChunkParams, TunnelOpenParams, open_tunnel_with,
};
use flx_daemon::{
    ChunkMacFields, DaemonClient, DaemonConfig, DaemonHandle, MAX_TUNNEL_HOPS,
    encode_standard_base64, sha256_hex, sign_chunk_mac, start_daemon,
};
use flx_i18n::{MessageKey, ResponseCode};
use flx_mesh::encode_hex;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

pub struct HopTelemetry {
    pub addr: SocketAddr,
    pub hits: Arc<AtomicUsize>,
    pub forwarded_targets: Arc<Mutex<Vec<String>>>,
    pub task: JoinHandle<()>,
}

pub fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w72b-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_daemon(tag: &str) -> (DaemonHandle, DaemonClient, LinkCoreClient, PathBuf) {
    let dir = unique_tmp_dir(tag);
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let token = fs::read_to_string(&tok_file).unwrap().trim().to_string();
    let client = DaemonClient::new(&sock, token.clone(), Some("en".into()));
    let link = LinkCoreClient::new(&sock, token, Some("en".into()));
    (handle, client, link, dir)
}

pub async fn add_circle_peer(
    h: &DaemonHandle,
    circle_id: &str,
    peer_id: &str,
    device_name: &str,
    online: bool,
) -> String {
    let owner = Actor::Human("owner".into());
    let mut c = h.runtime.wave31.circles.write().await;
    if c.get_circle(circle_id).is_none() {
        c.create_circle(circle_id, circle_id, &owner).unwrap();
    }
    let peer = c.add_peer(circle_id, peer_id, device_name, &owner).unwrap();
    if !online {
        c.disconnect_peer(circle_id, peer_id, &owner).unwrap();
    }
    peer.fqdn
}

pub async fn spawn_real_echo_server() -> (SocketAddr, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            hits_c.fetch_add(1, Ordering::Relaxed);
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 || s.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (addr, hits, task)
}

pub async fn spawn_real_socks5_hop(bind_ip: IpAddr) -> HopTelemetry {
    let listener = TcpListener::bind(SocketAddr::new(bind_ip, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let targets = Arc::new(Mutex::new(Vec::new()));
    let hits_c = Arc::clone(&hits);
    let targets_c = Arc::clone(&targets);
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let h = Arc::clone(&hits_c);
            let t = Arc::clone(&targets_c);
            tokio::spawn(async move {
                let mut greet = [0u8; 2];
                if client.read_exact(&mut greet).await.is_err() || greet[0] != 0x05 {
                    return;
                }
                let mut methods = vec![0u8; greet[1] as usize];
                if client.read_exact(&mut methods).await.is_err() {
                    return;
                }
                if client.write_all(&[0x05, 0x00]).await.is_err() {
                    return;
                }
                let mut req = [0u8; 4];
                if client.read_exact(&mut req).await.is_err() || req[0] != 0x05 || req[1] != 0x01 {
                    return;
                }
                let dest = match req[3] {
                    0x01 => {
                        let mut ip = [0u8; 4];
                        let mut port = [0u8; 2];
                        if client.read_exact(&mut ip).await.is_err()
                            || client.read_exact(&mut port).await.is_err()
                        {
                            return;
                        }
                        SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip)), u16::from_be_bytes(port))
                            .to_string()
                    }
                    0x04 => {
                        let mut ip = [0u8; 16];
                        let mut port = [0u8; 2];
                        if client.read_exact(&mut ip).await.is_err()
                            || client.read_exact(&mut port).await.is_err()
                        {
                            return;
                        }
                        SocketAddr::new(IpAddr::V6(Ipv6Addr::from(ip)), u16::from_be_bytes(port))
                            .to_string()
                    }
                    0x03 => {
                        let mut len = [0u8; 1];
                        if client.read_exact(&mut len).await.is_err() {
                            return;
                        }
                        let mut dom = vec![0u8; len[0] as usize];
                        let mut port = [0u8; 2];
                        if client.read_exact(&mut dom).await.is_err()
                            || client.read_exact(&mut port).await.is_err()
                        {
                            return;
                        }
                        format!(
                            "{}:{}",
                            String::from_utf8_lossy(&dom),
                            u16::from_be_bytes(port)
                        )
                    }
                    _ => return,
                };
                let Ok(mut upstream) = TcpStream::connect(&dest).await else {
                    let _ = client
                        .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                        .await;
                    return;
                };
                h.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut guard) = t.lock() {
                    guard.push(dest);
                }
                if client
                    .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                    .await
                    .is_err()
                {
                    return;
                }
                let _ = copy_bidirectional(&mut client, &mut upstream).await;
            });
        }
    });
    HopTelemetry {
        addr,
        hits,
        forwarded_targets: targets,
        task,
    }
}

pub async fn spawn_real_http_connect_hop(bind_ip: IpAddr) -> HopTelemetry {
    let listener = TcpListener::bind(SocketAddr::new(bind_ip, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let targets = Arc::new(Mutex::new(Vec::new()));
    let hits_c = Arc::clone(&hits);
    let targets_c = Arc::clone(&targets);
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let h = Arc::clone(&hits_c);
            let t = Arc::clone(&targets_c);
            tokio::spawn(async move {
                let mut buf = Vec::with_capacity(256);
                let mut b = [0u8; 1];
                while buf.len() < 4096 {
                    if client.read_exact(&mut b).await.is_err() {
                        return;
                    }
                    buf.push(b[0]);
                    if buf.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buf);
                let first = head.lines().next().unwrap_or("");
                let mut parts = first.split_whitespace();
                let (Some("CONNECT"), Some(authority)) = (parts.next(), parts.next()) else {
                    let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
                    return;
                };
                let Ok(mut upstream) = TcpStream::connect(authority).await else {
                    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                    return;
                };
                h.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut guard) = t.lock() {
                    guard.push(authority.to_string());
                }
                if client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await
                    .is_err()
                {
                    return;
                }
                let _ = copy_bidirectional(&mut client, &mut upstream).await;
            });
        }
    });
    HopTelemetry {
        addr,
        hits,
        forwarded_targets: targets,
        task,
    }
}

pub async fn make_signed_chunk_params(
    h: &DaemonHandle,
    ids: (&str, &str, &str),
    chunk_index: u32,
    offset: u64,
    data: &[u8],
    expires_at_ms: u64,
) -> TransferChunkParams {
    let chunk_sha = sha256_hex(data);
    let circles = h.runtime.wave31.circles.read().await;
    let mac = sign_chunk_mac(
        &circles,
        &ChunkMacFields {
            circle_id: ids.0,
            transfer_id: ids.1,
            sender_peer_id: ids.2,
            chunk_index,
            offset,
            len: data.len() as u32,
            chunk_sha256: &chunk_sha,
            expires_at_ms,
        },
    )
    .unwrap();
    TransferChunkParams {
        transfer_id: ids.1.to_string(),
        chunk_index,
        offset,
        data_b64: encode_standard_base64(data),
        chunk_sha256: chunk_sha,
        circle_mac: encode_hex(&mac),
        sender_peer_id: Some(ids.2.to_string()),
        expires_at_ms: Some(expires_at_ms),
    }
}

pub fn has_part_files(dir: &Path) -> bool {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().starts_with(".flx-part."))
}

pub async fn assert_invalid_multihop_ssrf_matrix(
    link: &LinkCoreClient,
    lb_port: u16,
    work_fqdn: &str,
) {
    assert_eq!(MAX_TUNNEL_HOPS, 4);
    let work_hop = format!("{work_fqdn}:22");
    let lb_hop = format!("127.0.0.1:{lb_port}");
    for (hops, expect_ssrf) in [
        (vec![lb_hop.as_str()], true),
        (vec!["[::1]:1080"], true),
        (vec!["[64:ff9b::c000:201]:22"], true),
        (vec!["0x7f000001:22"], false),
        (vec!["bastion.local:22"], true),
        (vec![work_hop.as_str()], true),
        (
            vec![
                "198.51.100.1:22",
                "198.51.100.2:22",
                "198.51.100.3:22",
                "198.51.100.4:22",
                "198.51.100.5:22",
            ],
            false,
        ),
        (vec!["198.51.100.1:22", "198.51.100.1:2222"], false),
        (vec!["198.51.100.50:5432"], false),
    ] {
        let resp = open_tunnel_with(
            link,
            &TunnelOpenParams {
                target_host: "198.51.100.50".into(),
                target_port: 5432,
                via: Some("circle:personal".into()),
                owner_app: Some("sen".into()),
                via_hops: hops.iter().map(|s| (*s).to_string()).collect(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            resp.code,
            ResponseCode::InvalidArgument,
            "hops={hops:?} resp={resp:?}"
        );
        if expect_ssrf {
            assert_eq!(
                resp.message_key,
                MessageKey::ErrSubSsrfBlocked,
                "hops={hops:?} resp={resp:?}"
            );
        }
    }
}
