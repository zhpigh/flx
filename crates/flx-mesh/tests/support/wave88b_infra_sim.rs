//! Zero-mock real async `tokio::net::UdpSocket` infrastructure helpers for Wave 88B:
//! - `UdpStunResponder`: real RFC 5389 STUN Binding responder
//! - `UdpRelayForwarder`: zero-knowledge encrypted UDP relay (reads only routing tags)
//! - `UdpPortMappingGateway`: real UDP RFC 6887 PCP / RFC 6886 NAT-PMP responder
//! - Shared test fixture builders and polling helpers

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use flx_mesh::{
    NatPmpMapResponse, NatPmpResultCode, NatTraversalFrameKind, PCP_OPCODE_MAP, PCP_VERSION,
    PcpMapResponse, PcpResultCode, StunPacket, encode_nat_pmp_udp_response,
    encode_pcp_map_response, peek_traversal_relay_header,
};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Real local RFC 5389 UDP STUN responder echoing exact observed `XOR-MAPPED-ADDRESS`.
pub struct UdpStunResponder {
    pub addr: SocketAddr,
    stop_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl UdpStunResponder {
    pub async fn start() -> Self {
        let sock = UdpSocket::bind("127.0.0.1:0").await.expect("bind stun");
        let addr = sock.local_addr().expect("stun addr");
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            let mut buf = [0u8; 1500];
            loop {
                tokio::select! {
                    biased;
                    _ = stop_rx.changed() => break,
                    res = sock.recv_from(&mut buf) => {
                        let Ok((n, src)) = res else { break };
                        let Ok(pkt) = StunPacket::decode(&buf[..n]) else { continue };
                        let resp = StunPacket::binding_success(pkt.transaction_id, src).encode();
                        let _ = sock.send_to(&resp, src).await;
                    }
                }
            }
        });
        Self {
            addr,
            stop_tx,
            task,
        }
    }
}

impl Drop for UdpStunResponder {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(true);
        self.task.abort();
    }
}

/// Zero-knowledge real UDP relay forwarding opaque `FLXN` AEAD ciphertext by routing tag.
pub struct UdpRelayForwarder {
    pub addr: SocketAddr,
    forwarded: Arc<AtomicU64>,
    captured: Arc<Mutex<Vec<Vec<u8>>>>,
    stop_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl UdpRelayForwarder {
    pub async fn start() -> Self {
        let sock = UdpSocket::bind("127.0.0.1:0").await.expect("bind relay");
        let addr = sock.local_addr().expect("relay addr");
        let forwarded = Arc::new(AtomicU64::new(0));
        let captured: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let fwd_ref = Arc::clone(&forwarded);
        let cap_ref = Arc::clone(&captured);

        let task = tokio::spawn(async move {
            let mut peers: BTreeMap<[u8; 8], SocketAddr> = BTreeMap::new();
            let mut buf = [0u8; 2200];
            loop {
                tokio::select! {
                    biased;
                    _ = stop_rx.changed() => break,
                    res = sock.recv_from(&mut buf) => {
                        let Ok((n, src)) = res else { break };
                        let Some(hdr) = peek_traversal_relay_header(&buf[..n]) else { continue };
                        peers.insert(hdr.sender_tag, src);
                        if hdr.kind == NatTraversalFrameKind::RelayRegister {
                            continue;
                        }
                        if let Some(&dst) = peers.get(&hdr.target_tag)
                            && sock.send_to(&buf[..n], dst).await.is_ok()
                        {
                            fwd_ref.fetch_add(1, Ordering::Relaxed);
                            let mut cap = cap_ref.lock().unwrap();
                            if cap.len() < 64 {
                                cap.push(buf[..n].to_vec());
                            }
                        }
                    }
                }
            }
        });
        Self {
            addr,
            forwarded,
            captured,
            stop_tx,
            task,
        }
    }

    pub fn forwarded_count(&self) -> u64 {
        self.forwarded.load(Ordering::Relaxed)
    }

    pub fn captured_wire_frames(&self) -> Vec<Vec<u8>> {
        self.captured.lock().unwrap().clone()
    }
}

impl Drop for UdpRelayForwarder {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(true);
        self.task.abort();
    }
}

/// Configurable behavior for real-UDP PCP/NAT-PMP gateway simulator.
#[derive(Debug, Clone, Copy)]
pub enum PortMapGatewayBehavior {
    PcpSuccess {
        external_port: u16,
        external_ip: IpAddr,
        lease_secs: u32,
    },
    RejectBoth {
        pcp_code: PcpResultCode,
        pmp_code: NatPmpResultCode,
    },
    Silent,
}

/// Real UDP responder implementing RFC 6887 PCP and RFC 6886 NAT-PMP wire protocols.
pub struct UdpPortMappingGateway {
    pub addr: SocketAddr,
    stop_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl UdpPortMappingGateway {
    pub async fn start(behavior: PortMapGatewayBehavior) -> Self {
        let sock = UdpSocket::bind("127.0.0.1:0").await.expect("bind gw");
        let addr = sock.local_addr().expect("gw addr");
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            let mut buf = [0u8; 256];
            loop {
                tokio::select! {
                    biased;
                    _ = stop_rx.changed() => break,
                    res = sock.recv_from(&mut buf) => {
                        let Ok((n, src)) = res else { break };
                        match behavior {
                            PortMapGatewayBehavior::Silent => {}
                            PortMapGatewayBehavior::PcpSuccess { external_port, external_ip, lease_secs } => {
                                if n >= 60 && buf[0] == PCP_VERSION && buf[1] == PCP_OPCODE_MAP {
                                    let mut nonce = [0u8; 12];
                                    nonce.copy_from_slice(&buf[24..36]);
                                    let internal_port = u16::from_be_bytes([buf[40], buf[41]]);
                                    let resp = encode_pcp_map_response(&PcpMapResponse {
                                        result_code: PcpResultCode::Success,
                                        lifetime_secs: lease_secs,
                                        epoch_secs: 42,
                                        nonce,
                                        protocol: buf[36],
                                        internal_port,
                                        assigned_external_port: external_port,
                                        assigned_external_ip: external_ip,
                                    });
                                    let _ = sock.send_to(&resp, src).await;
                                }
                            }
                            PortMapGatewayBehavior::RejectBoth { pcp_code, pmp_code } => {
                                if n >= 60 && buf[0] == PCP_VERSION && buf[1] == PCP_OPCODE_MAP {
                                    let mut nonce = [0u8; 12];
                                    nonce.copy_from_slice(&buf[24..36]);
                                    let internal_port = u16::from_be_bytes([buf[40], buf[41]]);
                                    let resp = encode_pcp_map_response(&PcpMapResponse {
                                        result_code: pcp_code,
                                        lifetime_secs: 0,
                                        epoch_secs: 42,
                                        nonce,
                                        protocol: buf[36],
                                        internal_port,
                                        assigned_external_port: 0,
                                        assigned_external_ip: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                                    });
                                    let _ = sock.send_to(&resp, src).await;
                                } else if n >= 12 && buf[0] == 0 && buf[1] == 1 {
                                    let internal_port = u16::from_be_bytes([buf[4], buf[5]]);
                                    let resp = encode_nat_pmp_udp_response(&NatPmpMapResponse {
                                        result_code: pmp_code,
                                        epoch_secs: 42,
                                        internal_port,
                                        assigned_external_port: 0,
                                        lifetime_secs: 0,
                                    });
                                    let _ = sock.send_to(&resp, src).await;
                                }
                            }
                        }
                    }
                }
            }
        });
        Self {
            addr,
            stop_tx,
            task,
        }
    }
}

impl Drop for UdpPortMappingGateway {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(true);
        self.task.abort();
    }
}
