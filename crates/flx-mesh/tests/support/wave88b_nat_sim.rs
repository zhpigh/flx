//! Zero-mock real async `tokio::net::UdpSocket` NAT box simulator (`Symmetric` with
//! deterministic sequential stride + RFC 4787 address-port-dependent inbound filtering,
//! and `EndpointIndependentCone`).

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use flx_mesh::{decode_gateway_frame, encode_gateway_frame};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Operating mode for the real-UDP NAT forwarding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NatBoxMode {
    Symmetric { stride: u16, pool_size: usize },
    EndpointIndependentCone,
}

/// Real async `UdpSocket` NAT forwarding box.
pub struct SymmetricNatBox {
    lan_addr: SocketAddr,
    mappings_created: Arc<AtomicU64>,
    dropped_by_filter: Arc<AtomicU64>,
    dropped_by_block: Arc<AtomicU64>,
    stop_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl SymmetricNatBox {
    /// Start a real-UDP NAT box (`Symmetric` with deterministic sequential stride or `Cone`).
    /// When `allowed_only` is `Some(list)`, packets to destinations outside `list` are dropped
    /// (simulating carrier-grade symmetric NAT blocking all direct P2P traffic).
    pub async fn start(mode: NatBoxMode, allowed_only: Option<Vec<SocketAddr>>) -> Self {
        let lan_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("bind nat lan"));
        let lan_addr = lan_sock.local_addr().expect("nat lan addr");
        let wan_pool = match mode {
            NatBoxMode::Symmetric { stride, pool_size } => {
                reserve_stride_sockets(stride.max(1), pool_size.clamp(4, 48)).await
            }
            NatBoxMode::EndpointIndependentCone => {
                vec![Arc::new(
                    UdpSocket::bind("127.0.0.1:0").await.expect("bind cone wan"),
                )]
            }
        };

        let mappings_created = Arc::new(AtomicU64::new(0));
        let dropped_by_filter = Arc::new(AtomicU64::new(0));
        let dropped_by_block = Arc::new(AtomicU64::new(0));
        let (stop_tx, mut stop_rx) = watch::channel(false);

        let mappings_ref = Arc::clone(&mappings_created);
        let filter_ref = Arc::clone(&dropped_by_filter);
        let block_ref = Arc::clone(&dropped_by_block);

        let task = tokio::spawn(async move {
            let mut pool_iter = wan_pool.into_iter();
            let cone_sock: Option<Arc<UdpSocket>> = match mode {
                NatBoxMode::EndpointIndependentCone => pool_iter.next(),
                NatBoxMode::Symmetric { .. } => None,
            };
            let mut cone_started = false;
            let cone_client: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
            let mut sym_table: BTreeMap<SocketAddr, Arc<UdpSocket>> = BTreeMap::new();
            let mut child_tasks: Vec<JoinHandle<()>> = Vec::new();
            let mut buf = [0u8; 2300];

            loop {
                tokio::select! {
                    biased;
                    _ = stop_rx.changed() => break,
                    res = lan_sock.recv_from(&mut buf) => {
                        let Ok((n, client_lan)) = res else { break };
                        let Ok((dst, payload)) = decode_gateway_frame(&buf[..n]) else { continue };
                        if let Some(ref allow) = allowed_only
                            && !allow.contains(&dst)
                        {
                            block_ref.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        match mode {
                            NatBoxMode::EndpointIndependentCone => {
                                *cone_client.lock().unwrap() = Some(client_lan);
                                if let Some(ref wan) = cone_sock {
                                    if !cone_started {
                                        cone_started = true;
                                        mappings_ref.fetch_add(1, Ordering::Relaxed);
                                        child_tasks.push(spawn_cone_rx(
                                            Arc::clone(wan),
                                            Arc::clone(&lan_sock),
                                            Arc::clone(&cone_client),
                                            stop_rx.clone(),
                                        ));
                                    }
                                    let _ = wan.send_to(payload, dst).await;
                                }
                            }
                            NatBoxMode::Symmetric { .. } => {
                                let wan = if let Some(existing) = sym_table.get(&dst) {
                                    Arc::clone(existing)
                                } else if let Some(fresh) = pool_iter.next() {
                                    mappings_ref.fetch_add(1, Ordering::Relaxed);
                                    sym_table.insert(dst, Arc::clone(&fresh));
                                    child_tasks.push(spawn_sym_rx(
                                        Arc::clone(&fresh),
                                        Arc::clone(&lan_sock),
                                        dst,
                                        client_lan,
                                        Arc::clone(&filter_ref),
                                        stop_rx.clone(),
                                    ));
                                    fresh
                                } else {
                                    continue;
                                };
                                let _ = wan.send_to(payload, dst).await;
                            }
                        }
                    }
                }
            }
            for t in child_tasks {
                t.abort();
            }
        });

        Self {
            lan_addr,
            mappings_created,
            dropped_by_filter,
            dropped_by_block,
            stop_tx,
            task,
        }
    }

    pub fn lan_addr(&self) -> SocketAddr {
        self.lan_addr
    }

    pub fn mappings_created(&self) -> u64 {
        self.mappings_created.load(Ordering::Relaxed)
    }

    pub fn dropped_by_filter(&self) -> u64 {
        self.dropped_by_filter.load(Ordering::Relaxed)
    }

    pub fn dropped_by_block(&self) -> u64 {
        self.dropped_by_block.load(Ordering::Relaxed)
    }
}

impl Drop for SymmetricNatBox {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(true);
        self.task.abort();
    }
}

fn spawn_cone_rx(
    wan: Arc<UdpSocket>,
    lan: Arc<UdpSocket>,
    cli: Arc<Mutex<Option<SocketAddr>>>,
    mut stop: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut wbuf = [0u8; 2200];
        loop {
            tokio::select! {
                biased;
                _ = stop.changed() => break,
                res = wan.recv_from(&mut wbuf) => {
                    let Ok((wn, wsrc)) = res else { break };
                    let target = *cli.lock().unwrap();
                    if let Some(c) = target
                        && let Ok(enc) = encode_gateway_frame(wsrc, &wbuf[..wn])
                    {
                        let _ = lan.send_to(&enc, c).await;
                    }
                }
            }
        }
    })
}

fn spawn_sym_rx(
    wan: Arc<UdpSocket>,
    lan: Arc<UdpSocket>,
    expected_dst: SocketAddr,
    client_lan: SocketAddr,
    filter_drops: Arc<AtomicU64>,
    mut stop: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut wbuf = [0u8; 2200];
        loop {
            tokio::select! {
                biased;
                _ = stop.changed() => break,
                res = wan.recv_from(&mut wbuf) => {
                    let Ok((wn, wsrc)) = res else { break };
                    if wsrc != expected_dst {
                        filter_drops.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    if let Ok(enc) = encode_gateway_frame(wsrc, &wbuf[..wn]) {
                        let _ = lan.send_to(&enc, client_lan).await;
                    }
                }
            }
        }
    })
}

async fn reserve_stride_sockets(stride: u16, count: usize) -> Vec<Arc<UdpSocket>> {
    for _ in 0..64 {
        let mut r = [0u8; 2];
        let _ = getrandom::fill(&mut r);
        let base = 24_000u16 + (u16::from_be_bytes(r) % 30_000);
        let mut socks = Vec::with_capacity(count);
        let mut ok = true;
        for i in 0..count {
            let Some(port) = base.checked_add((i as u16).saturating_mul(stride)) else {
                ok = false;
                break;
            };
            if port < 1024 {
                ok = false;
                break;
            }
            match UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).await {
                Ok(s) => socks.push(Arc::new(s)),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && socks.len() == count {
            return socks;
        }
    }
    panic!("failed to reserve contiguous stride UDP socket pool");
}
