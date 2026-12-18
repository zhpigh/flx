//! Wave 61 zero-mock `conn_tracker`, `mixed_port` rebind, and relay cancellation audit tests:
//! - P1-2: `ConnTracker` lock-serialized `closed_flag` eliminates drop vs close/close_all TOCTOU.
//! - P1-3: `mixed_port` hot-reload preserves `conn_hook` (`conn.list` / `conn.close`).
//! - P2-3: Bounded cancellation shutdown against blackhole `poll_shutdown` upstream.

use std::io;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::pin::Pin;
use std::sync::{Arc, Barrier};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use flx_core::isolated_proxy::hook::relay_with_optional_hook;
use flx_core::outbound::BoxedStream;
use flx_core::{ProxyConnHook, ProxyConnMeta};
use flx_daemon::link_core::{ConnListParams, LinkCoreClient, conn_close, conn_list};
use flx_daemon::{ConnOpenSpec, ConnTracker, DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};

fn tcp_spec(host: String) -> ConnOpenSpec {
    ConnOpenSpec {
        network: "tcp".into(),
        host,
        port: 443,
        rule_type: "FINAL".into(),
        rule_payload: "direct".into(),
        group: None,
        outbound: "direct".into(),
        circle_id: None,
    }
}

#[test]
fn wave61_p1_2_conn_tracker_concurrent_drop_vs_close_and_close_all_no_drift() {
    const SINGLE_ROUNDS: usize = 200;
    const BULK_ROUNDS: usize = 200;
    let total = SINGLE_ROUNDS + BULK_ROUNDS;
    let tracker = ConnTracker::with_limits(512, 1024);

    for i in 0..SINGLE_ROUNDS {
        let guard = tracker
            .try_register(tcp_spec(format!("race-{i}.example.test")))
            .unwrap();
        let (id, barrier, t2) = (
            guard.id().to_string(),
            Arc::new(Barrier::new(2)),
            tracker.clone(),
        );
        let b2 = Arc::clone(&barrier);
        let th = std::thread::spawn(move || {
            b2.wait();
            let _ = t2.close(&id);
        });
        barrier.wait();
        drop(guard);
        th.join().unwrap();
    }

    for batch in 0..(BULK_ROUNDS / 4) {
        let guards: Vec<_> = (0..4)
            .map(|j| {
                tracker
                    .try_register(tcp_spec(format!("bulk-{batch}-{j}.example.test")))
                    .unwrap()
            })
            .collect();
        let (barrier, t2) = (Arc::new(Barrier::new(2)), tracker.clone());
        let b2 = Arc::clone(&barrier);
        let th = std::thread::spawn(move || {
            b2.wait();
            let _ = t2.close_all();
        });
        barrier.wait();
        drop(guards);
        th.join().unwrap();
    }

    let st = tracker.stats();
    assert_eq!((st.active_count, st.closed_history_count), (0, total));
    assert_eq!(
        (st.total_opened, st.total_closed),
        (total as u64, total as u64)
    );
}

async fn set_config_r2(client: &DaemonClient, key: &str, value: Value) {
    let prev = client
        .call("config.preview", json!({ "key": key, "value": value }))
        .await;
    assert_eq!(prev.code, ResponseCode::Ok, "{prev:?}");
    let tok_env = client
        .call(
            "config.issue_token",
            json!({
                "ops_hash": prev.facts["preview"]["ops_hash"],
                "risk": "R2",
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(tok_env.code, ResponseCode::Ok, "{tok_env:?}");
    let res = client
        .call(
            "config.set",
            json!({
                "key": key,
                "value": value,
                "confirm_token": tok_env.facts["confirm_token"]["token"],
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(res.code, ResponseCode::Ok, "{res:?}");
}

#[tokio::test]
async fn wave61_p1_3_mixed_port_hot_reload_preserves_conn_hook() {
    let echo_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_addr = echo_listener.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        while let Ok((mut s, _)) = echo_listener.accept().await {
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

    let now_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("flx-w61-mix-{}-{now_ns}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let free_port = || {
        StdTcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    };
    let (port_a, port_b) = (free_port(), free_port());
    let (sock, tok_file) = (dir.join("flx.sock"), dir.join("flx.token"));
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some(SocketAddr::from(([127, 0, 0, 1], port_a))),
    })
    .await
    .unwrap();
    handle
        .runtime
        .iceberg
        .configure_sovereign_root(dir.join("sovereign"))
        .unwrap();
    let tok = std::fs::read_to_string(&tok_file)
        .unwrap()
        .trim()
        .to_string();
    let client = DaemonClient::new(&sock, tok.clone(), Some("en".into()));
    let link = LinkCoreClient::new(&sock, tok, Some("en".into()));

    set_config_r2(&client, "mixed_port", json!(port_a)).await;
    set_config_r2(&client, "mixed_port", json!(port_b)).await;

    let mut proxy = TcpStream::connect(("127.0.0.1", port_b)).await.unwrap();
    let req = format!(
        "CONNECT 127.0.0.1:{p} HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\n\r\n",
        p = echo_addr.port()
    );
    proxy.write_all(req.as_bytes()).await.unwrap();
    let mut hdr = vec![0u8; 128];
    let n = proxy.read(&mut hdr).await.unwrap();
    assert!(String::from_utf8_lossy(&hdr[..n]).contains("200"));
    proxy.write_all(b"rebound-mixed-ok").await.unwrap();
    let mut pong = [0u8; 16];
    proxy.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"rebound-mixed-ok");

    let active = conn_list(&link, &ConnListParams::default()).await;
    assert_eq!(
        (active.code, active.facts["count"].as_u64()),
        (ResponseCode::Ok, Some(1))
    );
    let cid = active.facts["connections"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        active.facts["connections"][0]["upload_bytes"]
            .as_u64()
            .unwrap()
            >= 16
    );
    assert!(
        active.facts["connections"][0]["download_bytes"]
            .as_u64()
            .unwrap()
            >= 16
    );

    let closed = conn_close(&link, &cid).await;
    assert_eq!(
        (closed.code, closed.facts["closed"].as_bool()),
        (ResponseCode::Ok, Some(true))
    );
    let mut eof = [0u8; 4];
    let res = tokio::time::timeout(Duration::from_secs(2), proxy.read(&mut eof))
        .await
        .expect("rebound mixed stream must abort on conn.close");
    assert!(matches!(res, Ok(0) | Err(_)), "{res:?}");

    handle.shutdown().await;
    echo_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

struct BlackholeShutdownStream;

impl AsyncRead for BlackholeShutdownStream {
    fn poll_read(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        _: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Poll::Pending
    }
}

impl AsyncWrite for BlackholeShutdownStream {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Poll::Ready(Ok(buf.len()))
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Pending
    }
}

#[tokio::test]
async fn wave61_p2_3_cancel_shutdown_bounded_against_blackhole_upstream() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let accept_task = tokio::spawn(async move { listener.accept().await.unwrap().0 });
    let _peer_end = TcpStream::connect(addr).await.unwrap();
    let mut server_end = accept_task.await.unwrap();

    let tracker = Arc::new(ConnTracker::new());
    let hook: Arc<dyn ProxyConnHook> = Arc::clone(&tracker) as Arc<dyn ProxyConnHook>;
    let mut upstream: BoxedStream = Box::new(BlackholeShutdownStream);
    let meta = ProxyConnMeta {
        network: "tcp".into(),
        host: "blackhole.example.test".into(),
        port: 443,
        rule_type: "ISOLATED_PROXY".into(),
        rule_payload: "direct".into(),
        group: None,
        outbound: "direct".into(),
        circle_id: None,
    };

    let t_cancel = Arc::clone(&tracker);
    let cancel_task = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(t_cancel.close_all(), 1);
    });

    let started = Instant::now();
    tokio::time::timeout(
        Duration::from_secs(2),
        relay_with_optional_hook(&mut server_end, &mut upstream, Some(&hook), meta, 0),
    )
    .await
    .expect("relay cancellation must not hang on blackhole poll_shutdown");
    cancel_task.await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(tracker.stats().active_count, 0);
}
