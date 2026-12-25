//! Managed lifecycle for `flx-daemon`'s live Zero-VPS Mesh Transport session (`ZeroVpsMeshSession`),
//! shared safely across JSON-RPC handlers (`mesh.ping`, `mesh.transport_status`) and `flx-ffi::TunFdPump`.

use std::io::Error;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj};
use flx_mesh::{
    DEFAULT_SERVERLESS_RELAY_URLS, DEFAULT_ZERO_VPS_STUN_SERVERS, SocketProtectFn,
    ZeroVpsMeshSession, ZeroVpsSessionConfig, ZeroVpsTransportStatus, discover_global_ipv6,
    discover_physical_ipv4,
};
use serde_json::Value;
use tokio::sync::RwLock;

use crate::handlers_v1_mesh::parse_str_array;
use crate::runtime::DaemonRuntime;

#[derive(Default)]
pub struct ZeroVpsMeshManager {
    session: RwLock<Option<Arc<ZeroVpsMeshSession>>>,
    active_circle_hash: RwLock<Option<String>>,
    protect_fd: Mutex<Option<SocketProtectFn>>,
}

impl std::fmt::Debug for ZeroVpsMeshManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZeroVpsMeshManager").finish()
    }
}

impl ZeroVpsMeshManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attach or clear a platform socket-protection callback (e.g. Android `VpnService.protect`).
    pub fn set_protect_fd(&self, cb: Option<SocketProtectFn>) {
        if let Ok(mut g) = self.protect_fd.lock() {
            *g = cb;
        }
    }

    pub fn protect_fd_clone(&self) -> Option<SocketProtectFn> {
        self.protect_fd.lock().ok().and_then(|g| g.clone())
    }

    pub async fn active_session(&self) -> Option<Arc<ZeroVpsMeshSession>> {
        self.session.read().await.clone()
    }

    pub async fn active_circle_hash(&self) -> Option<String> {
        self.active_circle_hash.read().await.clone()
    }

    /// Start (or replace) the active Zero-VPS Mesh Transport session.
    #[inline(never)]
    pub async fn start_session(
        &self,
        mut cfg: ZeroVpsSessionConfig,
    ) -> Result<ZeroVpsTransportStatus, Error> {
        if cfg.protect_fd.is_none() {
            cfg.protect_fd = self.protect_fd_clone();
        }
        let session = Arc::new(start_standalone_zero_vps_session(cfg).await?);
        let status = session.transport_status().await?;
        *self.active_circle_hash.write().await = Some(status.circle_topic_hash.clone());
        *self.session.write().await = Some(session);
        Ok(status)
    }

    /// Stop the active Zero-VPS Mesh Transport session, if any.
    pub async fn stop_session(&self) -> bool {
        *self.active_circle_hash.write().await = None;
        self.session.write().await.take().is_some()
    }

    /// Forward a raw TUN IPv4 ICMP Echo Request over the active Zero-VPS session (for `flx-ffi`).
    pub async fn forward_tun_icmp(&self, raw_ipv4: Vec<u8>, wait: Duration) -> Option<Vec<u8>> {
        let sess = self.active_session().await?;
        sess.forward_raw_l3(raw_ipv4, wait).await.ok()
    }

    /// Return live transport status if a session is running, or truthful zero-VPS standby posture.
    #[inline(never)]
    pub async fn status_json(
        &self,
        local_node_id: &str,
        local_virtual_ip: Ipv4Addr,
        custom_relay_url: Option<String>,
    ) -> Value {
        let default_relays = Value::Array(
            DEFAULT_SERVERLESS_RELAY_URLS
                .iter()
                .map(|(u, _)| Value::String((*u).to_string()))
                .collect(),
        );
        let default_stun = Value::Array(
            DEFAULT_ZERO_VPS_STUN_SERVERS
                .iter()
                .map(|(h, p)| Value::String(format!("{h}:{p}")))
                .collect(),
        );
        if let Some(sess) = self.active_session().await
            && let Ok(st) = sess.transport_status().await
        {
            let mut val = zero_vps_status_to_json(&st);
            if let Some(map) = val.as_object_mut() {
                map.insert("custom_relay_url".to_string(), json!(custom_relay_url));
                map.insert("default_serverless_relays".to_string(), default_relays);
                map.insert("default_stun_servers".to_string(), default_stun);
            }
            return val;
        }
        let lan_v4 = discover_physical_ipv4().map(|ip| ip.to_string());
        let global_v6 = discover_global_ipv6().map(|ip| ip.to_string());
        json!({
            "active": false,
            "zero_vps_mode": true,
            "node_id": local_node_id,
            "local_virtual_ip": local_virtual_ip.to_string(),
            "local_lan_v4": lan_v4,
            "local_global_v6": global_v6,
            "custom_relay_url": custom_relay_url,
            "default_serverless_relays": default_relays,
            "default_stun_servers": default_stun,
            "peers": Value::Array(Vec::new()),
        })
    }
}

/// Build a validated `ZeroVpsSessionConfig` from RPC params + daemon sovereign mesh defaults.
pub(crate) async fn build_zero_vps_session_cfg(
    rt: &DaemonRuntime,
    obj: &JsonObj<'_>,
) -> Result<ZeroVpsSessionConfig, GuardrailError> {
    let (default_node, default_vip, default_secret) = {
        let mesh = rt.mesh.read().await;
        let snap = mesh.status_snapshot();
        let v4 = match snap.local_virtual_ip {
            IpAddr::V4(ip) => ip,
            IpAddr::V6(_) => Ipv4Addr::new(100, 64, 1, 1),
        };
        let secret = format!(
            "flx-sovereign-{}-{}",
            snap.network_name, snap.local_pubkey_fingerprint
        );
        (snap.local_node_id, v4, secret)
    };
    let node_id = obj.opt_str("node_id")?.unwrap_or(default_node);
    let local_vip = match obj.opt_str("virtual_ip")? {
        Some(raw) => raw
            .parse::<Ipv4Addr>()
            .map_err(|_| GuardrailError::invalid_argument("virtual_ip", "invalid IPv4 address"))?,
        None => default_vip,
    };
    let circle_secret = obj.opt_str("circle_secret")?.unwrap_or(default_secret);
    let mut cfg = ZeroVpsSessionConfig::new(node_id, local_vip, circle_secret);

    if let Some(urls) = parse_str_array(obj, "relay_urls")? {
        if !urls.is_empty() {
            cfg.relay_urls = urls;
        }
    } else if let Some(single) = obj.opt_str("relay_url")? {
        cfg.relay_urls = vec![single];
    } else {
        cfg.relay_urls = DEFAULT_SERVERLESS_RELAY_URLS
            .iter()
            .map(|(u, _)| (*u).to_string())
            .collect();
    }

    if obj.opt_bool("disable_stun")?.unwrap_or(false) {
        cfg.stun_servers.clear();
    } else if let Some(stuns) = parse_str_array(obj, "stun_servers")? {
        cfg.stun_servers = stuns
            .into_iter()
            .filter_map(|s| {
                let (h, p) = s.rsplit_once(':')?;
                Some((h.to_string(), p.parse::<u16>().ok()?))
            })
            .collect();
    } else {
        cfg.stun_servers = DEFAULT_ZERO_VPS_STUN_SERVERS
            .iter()
            .map(|(h, p)| ((*h).to_string(), *p))
            .collect();
    }
    if let Some(ms) = obj.opt_u64("failover_timeout_ms")? {
        cfg.failover_timeout = Duration::from_millis(ms);
    }
    if let Some(v6) = obj.opt_bool("enable_ipv6")? {
        cfg.enable_ipv6 = v6;
    }
    Ok(cfg)
}

/// Single monomorphization entry point for starting a `ZeroVpsMeshSession` (shared by daemon & CLI).
#[inline(never)]
pub async fn start_standalone_zero_vps_session(
    cfg: ZeroVpsSessionConfig,
) -> Result<ZeroVpsMeshSession, Error> {
    ZeroVpsMeshSession::start(cfg).await
}

fn nat_type_str(nat: flx_mesh::NatType) -> &'static str {
    match nat {
        flx_mesh::NatType::OpenInternet => "open_internet",
        flx_mesh::NatType::FullOrRestrictedCone => "full_or_restricted_cone",
        flx_mesh::NatType::Symmetric => "symmetric",
        flx_mesh::NatType::UdpBlocked => "udp_blocked",
        flx_mesh::NatType::Unknown => "unknown",
    }
}

fn opt_addr_str(a: Option<std::net::SocketAddr>) -> Option<String> {
    a.map(|s| s.to_string())
}

/// Render `ZeroVpsTransportStatus` into JSON using pure `Value` construction (zero `serde::Serializer` bloat).
#[inline(never)]
pub fn zero_vps_status_to_json(st: &ZeroVpsTransportStatus) -> Value {
    let peers: Vec<Value> = st
        .peers
        .iter()
        .map(|p| {
            json!({
                "node_id": &p.node_id,
                "virtual_ip": p.virtual_ip.to_string(),
                "lan_v4": opt_addr_str(p.lan_v4),
                "srflx_v4": opt_addr_str(p.srflx_v4),
                "global_v6": opt_addr_str(p.global_v6),
                "nat_type": nat_type_str(p.nat_type),
                "active_tier": p.active_tier.as_str(),
                "direct_addr": opt_addr_str(p.direct_addr),
                "last_rtt_ms": p.last_rtt_ms,
            })
        })
        .collect();
    json!({
        "active": st.active,
        "zero_vps_mode": st.zero_vps_mode,
        "node_id": &st.node_id,
        "local_virtual_ip": st.local_virtual_ip.to_string(),
        "circle_topic_hash": &st.circle_topic_hash,
        "local_udp_v4": st.local_udp_v4.to_string(),
        "local_lan_v4": opt_addr_str(st.local_lan_v4),
        "stun_reflexive_v4": opt_addr_str(st.stun_reflexive_v4),
        "local_global_v6": opt_addr_str(st.local_global_v6),
        "nat_type": nat_type_str(st.nat_type),
        "stun_best_rtt_ms": st.stun_best_rtt_ms,
        "serverless_relay_provider": &st.serverless_relay_provider,
        "serverless_relay_connect_ms": st.serverless_relay_connect_ms,
        "direct_packets_tx": st.direct_packets_tx,
        "direct_packets_rx": st.direct_packets_rx,
        "relay_packets_tx": st.relay_packets_tx,
        "relay_packets_rx": st.relay_packets_rx,
        "failovers_to_relay": st.failovers_to_relay,
        "upgrades_to_direct": st.upgrades_to_direct,
        "last_failover_ms": st.last_failover_ms,
        "self_echo_replies": st.self_echo_replies,
        "peers": Value::Array(peers),
    })
}

/// Summary returned by `run_zero_vps_ping_batch`, shared between daemon RPC & standalone CLI.
#[derive(Debug)]
pub struct ZeroVpsPingBatchReport {
    pub peer_node_id: String,
    pub received: u16,
    pub avg_rtt_ms: Option<u32>,
    pub last_tier: Option<flx_mesh::ZeroVpsTransportTier>,
    pub facts: Value,
}

/// Execute `count` encrypted IPv4 ICMP Echo requests through `session` and build compact JSON facts.
#[inline(never)]
pub async fn run_zero_vps_ping_batch(
    session: &ZeroVpsMeshSession,
    target: &str,
    count: u16,
    timeout_ms: u64,
    interval_ms: u64,
) -> ZeroVpsPingBatchReport {
    let count = count.clamp(1, 20);
    let icmp_id = (std::process::id() as u16) ^ 0x464c;
    let mut packets = Vec::with_capacity(usize::from(count));
    let mut received = 0u16;
    let mut rtts: Vec<u32> = Vec::new();
    let mut last_tier = None;
    let mut last_provider = session.relay_provider.clone();
    let mut peer_node_id = target.to_string();

    for seq in 1..=count {
        let payload = format!("flx-zero-vps-icmp-seq-{seq}").into_bytes();
        match session
            .ping_ipv4(
                target,
                icmp_id,
                seq,
                payload,
                Duration::from_millis(timeout_ms),
            )
            .await
        {
            Ok(res) => {
                received += 1;
                rtts.push(res.rtt_ms);
                last_tier = Some(res.transport_tier);
                last_provider = res.relay_provider.clone();
                peer_node_id = res.target_node_id.clone();
                packets.push(json!({
                    "seq": seq,
                    "ok": true,
                    "reply_src_ip": res.reply_src_ip.to_string(),
                    "reply_dst_ip": res.reply_dst_ip.to_string(),
                    "rtt_ms": res.rtt_ms,
                    "rtt_us": res.rtt_us,
                    "transport_tier": res.transport_tier.as_str(),
                    "failover_occurred": res.failover_occurred,
                    "checksums_valid": res.checksums_valid,
                    "payload_matched": res.payload_matched,
                }));
            }
            Err(e) => {
                packets.push(json!({ "seq": seq, "ok": false, "error": e.to_string() }));
            }
        }
        if seq < count && interval_ms > 0 {
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
        }
    }

    let min_rtt_ms = rtts.iter().copied().min();
    let max_rtt_ms = rtts.iter().copied().max();
    let avg_rtt_ms = if rtts.is_empty() {
        None
    } else {
        Some((rtts.iter().map(|&r| u64::from(r)).sum::<u64>() / rtts.len() as u64) as u32)
    };
    let loss_pct = (u32::from(count - received) * 100) / u32::from(count);
    let facts = json!({
        "zero_vps_mode": true,
        "target": target,
        "peer_node_id": peer_node_id,
        "transmitted": count,
        "received": received,
        "packet_loss_pct": loss_pct,
        "min_rtt_ms": min_rtt_ms,
        "avg_rtt_ms": avg_rtt_ms,
        "max_rtt_ms": max_rtt_ms,
        "transport_tier": last_tier.map(flx_mesh::ZeroVpsTransportTier::as_str),
        "relay_provider": last_provider,
        "packets": packets,
    });
    ZeroVpsPingBatchReport {
        peer_node_id,
        received,
        avg_rtt_ms,
        last_tier,
        facts,
    }
}
