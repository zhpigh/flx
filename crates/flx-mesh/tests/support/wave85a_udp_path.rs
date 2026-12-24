//! Real loopback UDP fault-injection helper for Wave 85A multipath + DTN E2E tests.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use flx_mesh::{CandidatePathKind, CandidatePathSpec, CircleRootKey};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;

pub struct DelayedFaultableUdpPath {
    pub entry_addr: SocketAddr,
    blackhole: Arc<AtomicBool>,
    delay_ms: Arc<AtomicU64>,
    task: JoinHandle<()>,
}

impl DelayedFaultableUdpPath {
    pub async fn start_loopback(peer_addr: SocketAddr, initial_delay_ms: u64) -> io::Result<Self> {
        let front = Arc::new(UdpSocket::bind("127.0.0.1:0").await?);
        let back = Arc::new(UdpSocket::bind("127.0.0.1:0").await?);
        let entry_addr = front.local_addr()?;
        let blackhole = Arc::new(AtomicBool::new(false));
        let delay_ms = Arc::new(AtomicU64::new(initial_delay_ms));

        let f_rx = Arc::clone(&front);
        let b_rx = Arc::clone(&back);
        let bh = Arc::clone(&blackhole);
        let dly = Arc::clone(&delay_ms);

        let task = tokio::spawn(async move {
            let mut client_addr: Option<SocketAddr> = None;
            let mut fbuf = [0u8; 4096];
            let mut bbuf = [0u8; 4096];
            loop {
                tokio::select! {
                    res = f_rx.recv_from(&mut fbuf) => {
                        let Ok((n, src)) = res else { break };
                        client_addr = Some(src);
                        if bh.load(Ordering::Acquire) { continue; }
                        spawn_delayed_send(Arc::clone(&b_rx), fbuf[..n].to_vec(), peer_addr, &dly, &bh);
                    }
                    res = b_rx.recv_from(&mut bbuf) => {
                        let Ok((n, _)) = res else { break };
                        if bh.load(Ordering::Acquire) { continue; }
                        if let Some(dst) = client_addr {
                            spawn_delayed_send(Arc::clone(&f_rx), bbuf[..n].to_vec(), dst, &dly, &bh);
                        }
                    }
                }
            }
        });

        Ok(Self {
            entry_addr,
            blackhole,
            delay_ms,
            task,
        })
    }

    pub fn set_blackhole(&self, drop_all: bool) {
        self.blackhole.store(drop_all, Ordering::Release);
    }

    pub fn set_delay_ms(&self, ms: u64) {
        self.delay_ms.store(ms, Ordering::Release);
    }
}

fn spawn_delayed_send(
    sock: Arc<UdpSocket>,
    pkt: Vec<u8>,
    dst: SocketAddr,
    dly: &Arc<AtomicU64>,
    bh: &Arc<AtomicBool>,
) {
    let ms = dly.load(Ordering::Acquire);
    let bh_c = Arc::clone(bh);
    tokio::spawn(async move {
        if ms > 0 {
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        if !bh_c.load(Ordering::Acquire) {
            let _ = sock.send_to(&pkt, dst).await;
        }
    });
}

impl Drop for DelayedFaultableUdpPath {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn test_circle_key(seed: u8) -> CircleRootKey {
    CircleRootKey::derive(&[seed; 32], "personal", &[seed ^ 0x5A; 32])
}

pub fn path_spec(id: u8, kind: CandidatePathKind, addr: SocketAddr) -> CandidatePathSpec {
    CandidatePathSpec { id, kind, addr }
}

pub async fn wait_for_condition<F, Fut>(max_wait: Duration, mut pred: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = Instant::now() + max_wait;
    while Instant::now() < deadline {
        if pred().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(12)).await;
    }
    false
}
