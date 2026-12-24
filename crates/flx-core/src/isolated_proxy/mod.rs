mod client;
pub mod hook;

use crate::VecMap;
use std::io::{Error, ErrorKind};
use std::sync::{Arc, RwLock as StdRwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{RwLock, watch};
use tokio::task::JoinHandle;

use crate::isolated_proxy::client::run_isolated_client;
use crate::isolated_proxy::hook::ProxyConnHook;
use crate::outbound::Outbound;
use crate::plane::{ClientPlane, PlaneContext, QosClass, TrustLevel};

const MAX_ISOLATED_PROXY_TTL_SECS: u64 = 86_400;

/// Public descriptor for an active AI-isolated local proxy port (`127.0.0.1:0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsolatedProxyInfo {
    pub proxy_id: String,
    pub listen_addr: String,
    pub outbound: String,
    pub actor_id: String,
    pub reason: String,
    pub expires_at_ms: u64,
    #[serde(default)]
    pub client_plane: ClientPlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qos_class: Option<QosClass>,
    #[serde(default)]
    pub trust: TrustLevel,
}

#[derive(Debug)]
struct ActiveProxyEntry {
    info: IsolatedProxyInfo,
    shutdown_tx: Option<watch::Sender<bool>>,
    join: Option<JoinHandle<()>>,
}

/// Manages TTL-scoped isolated local proxy listeners bound to `127.0.0.1:0`
/// without mutating global routing tables.
#[derive(Debug, Default, Clone)]
pub struct IsolatedProxyManager {
    entries: Arc<RwLock<VecMap<String, ActiveProxyEntry>>>,
    conn_hook: Arc<StdRwLock<Option<Arc<dyn ProxyConnHook>>>>,
}

impl IsolatedProxyManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_conn_hook(&self, hook: Arc<dyn ProxyConnHook>) {
        if let Ok(mut g) = self.conn_hook.write() {
            *g = Some(hook);
        }
    }

    /// Spawn a real `127.0.0.1:0` proxy supporting HTTP CONNECT, plain HTTP proxy, and SOCKS5.
    pub async fn create(
        &self,
        proxy_id: String,
        outbound: Arc<dyn Outbound>,
        actor_id: String,
        reason: String,
        ttl: Duration,
    ) -> Result<IsolatedProxyInfo, std::io::Error> {
        self.create_with_context(
            proxy_id,
            outbound,
            actor_id,
            reason,
            ttl,
            &PlaneContext::default(),
        )
        .await
    }

    /// Spawn an isolated proxy carrying five-plane `client_plane` / `qos_class` / `trust` metadata.
    pub async fn create_with_context(
        &self,
        proxy_id: String,
        outbound: Arc<dyn Outbound>,
        actor_id: String,
        reason: String,
        ttl: Duration,
        ctx: &PlaneContext,
    ) -> Result<IsolatedProxyInfo, std::io::Error> {
        if ttl.is_zero() || ttl > Duration::from_secs(MAX_ISOLATED_PROXY_TTL_SECS) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "ttl must be > 0 and <= 86400 seconds",
            ));
        }

        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let local_addr = listener.local_addr()?;
        let now_ms = unix_now_ms();
        let ttl_ms = u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX);
        let expires_at_ms = now_ms.saturating_add(ttl_ms);

        let info = IsolatedProxyInfo {
            proxy_id: proxy_id.clone(),
            listen_addr: local_addr.to_string(),
            outbound: outbound.name().to_string(),
            actor_id,
            reason,
            expires_at_ms,
            client_plane: ctx.client_plane,
            qos_class: ctx.qos_class,
            trust: ctx.trust,
        };

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let shutdown_tx_bg = shutdown_tx.clone();
        let entries_ref = Arc::clone(&self.entries);
        let hook_ref = Arc::clone(&self.conn_hook);
        let id_clone = proxy_id.clone();
        let join = crate::spawn_boxed(async move {
            let sleep = tokio::time::sleep(ttl);
            tokio::pin!(sleep);
            loop {
                tokio::select! {
                    _ = &mut sleep => { let _ = shutdown_tx_bg.send(true); break; }
                    _ = shutdown_rx.changed() => { if *shutdown_rx.borrow() { break; } }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else { break };
                        let out_clone = Arc::clone(&outbound);
                        let conn_rx = shutdown_rx.clone();
                        let hook = hook_ref.read().ok().and_then(|g| g.clone());
                        let pid = id_clone.clone();
                        crate::spawn_boxed(run_isolated_client(stream, out_clone, pid, hook, conn_rx));
                    }
                }
            }
            drop(listener);
            entries_ref.write().await.remove(&id_clone);
        });

        {
            let mut guard = self.entries.write().await;
            guard.insert(
                proxy_id,
                ActiveProxyEntry {
                    info: info.clone(),
                    shutdown_tx: Some(shutdown_tx),
                    join: Some(join),
                },
            );
        }

        Ok(info)
    }

    /// List all currently active isolated proxy listeners.
    pub async fn list(&self) -> Vec<IsolatedProxyInfo> {
        let guard = self.entries.read().await;
        guard.values().map(|e| e.info.clone()).collect()
    }

    /// Revoke and deterministically await listener release for an isolated proxy.
    pub async fn revoke(&self, proxy_id: &str) -> bool {
        self.revoke_for_actor(proxy_id, None).await
    }

    /// Revoke an isolated proxy with optional `owner_actor` enforcement (RSI #21).
    /// When `owner_actor` is `Some(actor)`, foreign-owned entries are left untouched and `false`
    /// is returned identically to non-existent entries (zero cross-tenant existence oracle).
    pub async fn revoke_for_actor(&self, proxy_id: &str, owner_actor: Option<&str>) -> bool {
        let removed = {
            let mut guard = self.entries.write().await;
            let allowed = guard.get(proxy_id).is_some_and(|entry| {
                owner_actor.is_none_or(|expected| entry.info.actor_id == expected)
            });
            if allowed {
                guard.remove(proxy_id)
            } else {
                None
            }
        };
        if let Some(mut entry) = removed {
            if let Some(tx) = entry.shutdown_tx.take() {
                let _ = tx.send(true);
            }
            if let Some(join) = entry.join.take() {
                let _ = join.await;
            }
            true
        } else {
            false
        }
    }

    /// Gracefully stop all active isolated proxies and await deterministic socket release.
    pub async fn shutdown_all(&self) -> usize {
        let entries = {
            let mut guard = self.entries.write().await;
            std::mem::take(&mut *guard)
        };
        let count = entries.len();
        for (_, mut entry) in entries {
            if let Some(tx) = entry.shutdown_tx.take() {
                let _ = tx.send(true);
            }
            if let Some(join) = entry.join.take() {
                let _ = join.await;
            }
        }
        count
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
