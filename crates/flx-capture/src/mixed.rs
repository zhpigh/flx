use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use flx_core::{
    AdaptiveNodeScorer, FakeIpPool, Outbound, ProcessResolver, ProxyConnHook, RoutingEngine,
    RoutingMode, UnifiedDnsEngine,
};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{RwLock, oneshot};
use tokio::task::JoinHandle;

use crate::killswitch::KillSwitch;
use crate::mixed_handlers::handle_mixed_client;
use crate::tracker::{ConnectionTracker, InvalidationReport, TrackedConnInfo};
use crate::traffic::TrafficTracker;

/// Shared mutable routing state consulted by `MixedInbound` for every new connection.
#[derive(Debug)]
pub struct MixedRoutingState {
    pub engine: RoutingEngine,
    pub mode: RoutingMode,
    pub primary_outbound: String,
    pub outbounds: HashMap<String, Arc<dyn Outbound>>,
    pub outbound_groups: HashMap<String, Vec<String>>,
    pub latency_cache: HashMap<String, u64>,
    pub adaptive_scorer: Option<Arc<AdaptiveNodeScorer>>,
    pub process_resolver: Option<Arc<dyn ProcessResolver>>,
    pub fake_ip_pool: FakeIpPool,
    pub dns_engine: Arc<UnifiedDnsEngine>,
    pub sniffing_enabled: bool,
    pub conn_hook: Option<Arc<dyn ProxyConnHook>>,
}

impl MixedRoutingState {
    pub fn new(
        engine: RoutingEngine,
        mode: RoutingMode,
        primary_outbound: impl Into<String>,
        outbounds: HashMap<String, Arc<dyn Outbound>>,
    ) -> Self {
        Self {
            engine,
            mode,
            primary_outbound: primary_outbound.into(),
            outbounds,
            outbound_groups: HashMap::new(),
            latency_cache: HashMap::new(),
            adaptive_scorer: None,
            process_resolver: None,
            fake_ip_pool: FakeIpPool::default(),
            dns_engine: Arc::new(UnifiedDnsEngine::default()),
            sniffing_enabled: true,
            conn_hook: None,
        }
    }

    pub fn with_conn_hook(mut self, hook: Arc<dyn ProxyConnHook>) -> Self {
        self.conn_hook = Some(hook);
        self
    }

    pub fn with_dns_engine(mut self, dns_engine: Arc<UnifiedDnsEngine>) -> Self {
        self.dns_engine = dns_engine;
        self
    }

    pub fn with_outbound_groups(mut self, groups: HashMap<String, Vec<String>>) -> Self {
        self.outbound_groups = groups;
        self
    }

    pub fn with_adaptive_scorer(mut self, scorer: Arc<AdaptiveNodeScorer>) -> Self {
        self.adaptive_scorer = Some(scorer);
        self
    }

    pub fn with_process_resolver(mut self, resolver: Arc<dyn ProcessResolver>) -> Self {
        self.process_resolver = Some(resolver);
        self
    }
}

/// Snapshot of Mixed inbound runtime telemetry for CLI & daemon RPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MixedInboundStatus {
    pub listen_addr: String,
    pub active_connections: usize,
    pub connections: Vec<TrackedConnInfo>,
    pub last_invalidation: InvalidationReport,
}

/// Live handle to a single-port Mixed inbound (`HTTP CONNECT` + `HTTP proxy` + `SOCKS5`)
/// wired to `RoutingEngine`, `FakeIpPool`, `Sniffer`, `KillSwitch`, and `ConnectionTracker`.
#[derive(Debug)]
pub struct MixedInboundHandle {
    pub listen_addr: SocketAddr,
    state: Arc<RwLock<MixedRoutingState>>,
    tracker: ConnectionTracker,
    traffic: TrafficTracker,
    kill_switch: KillSwitch,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl MixedInboundHandle {
    /// Start a real single-port Mixed TCP listener bound strictly to a loopback address.
    pub async fn start(
        bind_addr: SocketAddr,
        initial_state: MixedRoutingState,
        kill_switch: KillSwitch,
    ) -> std::io::Result<Self> {
        if !bind_addr.ip().is_loopback() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("mixed inbound refuses non-loopback bind address {bind_addr}"),
            ));
        }
        let listener = TcpListener::bind(bind_addr).await?;
        Self::start_with_listener(listener, initial_state, kill_switch)
    }

    /// Start from a pre-bound loopback `std::net::TcpListener` for atomic zero-race `Rebind`.
    pub fn start_from_std(
        std_listener: std::net::TcpListener,
        initial_state: MixedRoutingState,
        kill_switch: KillSwitch,
    ) -> std::io::Result<Self> {
        let local = std_listener.local_addr()?;
        if !local.ip().is_loopback() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("mixed inbound refuses non-loopback bind address {local}"),
            ));
        }
        std_listener.set_nonblocking(true)?;
        let listener = TcpListener::from_std(std_listener)?;
        Self::start_with_listener(listener, initial_state, kill_switch)
    }

    fn start_with_listener(
        listener: TcpListener,
        initial_state: MixedRoutingState,
        kill_switch: KillSwitch,
    ) -> std::io::Result<Self> {
        let listen_addr = listener.local_addr()?;
        let state = Arc::new(RwLock::new(initial_state));
        let tracker = ConnectionTracker::new();
        let traffic = TrafficTracker::new();
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let state_loop = Arc::clone(&state);
        let tracker_loop = tracker.clone();
        let traffic_loop = traffic.clone();
        let ks_loop = kill_switch.clone();
        let join = flx_core::spawn_boxed(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, peer)) => {
                                let st = Arc::clone(&state_loop);
                                let tr = tracker_loop.clone();
                                let tf = traffic_loop.clone();
                                let ks = ks_loop.clone();
                                flx_core::spawn_boxed(async move {
                                    let _ = handle_mixed_client(stream, peer, st, tr, tf, ks).await;
                                });
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
            drop(listener);
            tracker_loop.cancel_all();
        });

        Ok(Self {
            listen_addr,
            state,
            tracker,
            traffic,
            kill_switch,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub fn tracker(&self) -> &ConnectionTracker {
        &self.tracker
    }

    pub fn traffic(&self) -> &TrafficTracker {
        &self.traffic
    }

    pub fn kill_switch(&self) -> &KillSwitch {
        &self.kill_switch
    }

    /// Atomically install a new routing state and trigger **selective connection invalidation**,
    /// disconnecting ONLY active connections whose routing decision changed.
    pub async fn update_routing_and_reconcile(
        &self,
        new_engine: RoutingEngine,
        new_mode: RoutingMode,
        new_primary_outbound: String,
        new_outbounds: Option<HashMap<String, Arc<dyn Outbound>>>,
    ) -> InvalidationReport {
        self.update_routing_with_groups(
            new_engine,
            new_mode,
            new_primary_outbound,
            new_outbounds,
            None,
        )
        .await
    }

    /// Atomically update routing engine, outbounds, and auto-region failover candidate groups.
    pub async fn update_routing_with_groups(
        &self,
        new_engine: RoutingEngine,
        new_mode: RoutingMode,
        new_primary_outbound: String,
        new_outbounds: Option<HashMap<String, Arc<dyn Outbound>>>,
        new_groups: Option<HashMap<String, Vec<String>>>,
    ) -> InvalidationReport {
        {
            let mut guard = self.state.write().await;
            guard.engine = new_engine.clone();
            guard.mode = new_mode;
            guard.primary_outbound = new_primary_outbound.clone();
            if let Some(obs) = new_outbounds {
                guard.outbounds = obs;
            }
            if let Some(groups) = new_groups {
                guard.outbound_groups = groups;
            }
        }
        self.tracker
            .reconcile_routing(&new_engine, new_mode, &new_primary_outbound)
    }

    /// Install or replace the local TCP peer -> process resolver for AppProcess routing rules.
    pub async fn set_process_resolver(&self, resolver: Option<Arc<dyn ProcessResolver>>) {
        self.state.write().await.process_resolver = resolver;
    }

    /// Update measured latency cache consulted by adaptive candidate ranking.
    pub async fn update_latency_cache(&self, cache: HashMap<String, u64>) {
        self.state.write().await.latency_cache = cache;
    }

    /// Evict all pooled outbound transport sessions (e.g. AnyTLS) on sleep-wake / network switch.
    pub async fn clear_outbound_session_pools(&self) -> usize {
        let guard = self.state.read().await;
        guard
            .outbounds
            .values()
            .map(|ob| ob.clear_session_pool())
            .sum()
    }

    pub fn status(&self) -> MixedInboundStatus {
        MixedInboundStatus {
            listen_addr: self.listen_addr.to_string(),
            active_connections: self.tracker.active_count(),
            connections: self.tracker.list(),
            last_invalidation: self.tracker.last_invalidation(),
        }
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}
