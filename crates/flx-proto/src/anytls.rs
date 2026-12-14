//! Pure-Rust AnyTLS client configuration and idle-aware multiplexed session pool (`AnyTlsOutbound`).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, OutboundNode, OutboundProtocol, TargetAddr, Transport};

use crate::anytls_session::AnyTlsOpenError;
pub use crate::anytls_session::AnyTlsSession;
use crate::anytls_wire::AnyTlsPaddingScheme;
use crate::transport::{TlsConfig, TlsTransport};

/// Declarative AnyTLS client configuration extracted from Clash YAML, URIs, or Sing-box JSON.
#[derive(Debug, Clone)]
pub struct AnyTlsConfig {
    pub server: TargetAddr,
    pub password: String,
    pub tls: TlsConfig,
    pub idle_session_check_interval: Duration,
    pub idle_session_timeout: Duration,
    pub min_idle_session: usize,
    pub client_fingerprint: Option<String>,
    pub padding: AnyTlsPaddingScheme,
}

impl AnyTlsConfig {
    /// Construct an `AnyTlsConfig` from a declarative `OutboundNode`.
    /// Enforces strict TLS certificate verification unless `skip-cert-verify` is explicitly true.
    pub fn from_node(node: &OutboundNode) -> Self {
        let opts = &node.transport_options;
        let sni = opt_any(opts, &["sni", "servername", "server_name"])
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if node.server.is_empty() {
                    "localhost".to_string()
                } else {
                    node.server.clone()
                }
            });
        let mut tls = TlsConfig::new(sni);
        if let Some(raw_alpn) = opts.get("alpn") {
            let parsed: Vec<Vec<u8>> = raw_alpn
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.as_bytes().to_vec())
                .collect();
            if !parsed.is_empty() {
                tls = tls.with_alpn(parsed);
            }
        }
        if is_truthy_any(
            opts,
            &[
                "skip-cert-verify",
                "skip_cert_verify",
                "insecure",
                "allow_insecure",
            ],
        ) {
            tls = tls.with_insecure_skip_verify(true);
        }
        if let Some(cert_b64) = opts.get("root_cert_der_b64")
            && let Ok(der) = STANDARD.decode(cert_b64.trim())
        {
            tls = tls.with_root_cert_der(der);
        }
        // Production Mihomo/Clash AnyTLS nodes specify server leaf cert SHA-256 pinning via `fingerprint`.
        // Note: empty or malformed `fingerprint` is passed through to fail closed in `build_tls_client_config`.
        if let Some(pin) = opt_any(opts, &["fingerprint", "cert_sha256_pin", "tls_fingerprint"]) {
            tls = tls.with_cert_sha256_pin(pin);
        }

        let check_secs = opt_u64_any(
            opts,
            &["idle-session-check-interval", "idle_session_check_interval"],
        )
        .unwrap_or(30)
        .clamp(1, 3600);
        let timeout_secs = opt_u64_any(opts, &["idle-session-timeout", "idle_session_timeout"])
            .unwrap_or(30)
            .clamp(1, 3600);
        let min_idle = opt_u64_any(opts, &["min-idle-session", "min_idle_session"])
            .unwrap_or(0)
            .min(16) as usize;
        let client_fingerprint = opt_any(opts, &["client-fingerprint", "client_fingerprint", "fp"])
            .filter(|s| !s.is_empty());

        Self {
            server: TargetAddr::Domain(node.server.clone(), node.port),
            password: node.credential_ref.clone().unwrap_or_default(),
            tls,
            idle_session_check_interval: Duration::from_secs(check_secs),
            idle_session_timeout: Duration::from_secs(timeout_secs),
            min_idle_session: min_idle,
            client_fingerprint,
            padding: AnyTlsPaddingScheme::default(),
        }
    }
}

/// Real AnyTLS outbound adapter with pooled TLS session multiplexing and strict TLS enforcement.
#[derive(Debug)]
pub struct AnyTlsOutbound {
    name: String,
    config: AnyTlsConfig,
    transport: Arc<dyn Transport>,
    pool: Arc<StdMutex<Vec<Arc<AnyTlsSession>>>>,
}

impl AnyTlsOutbound {
    pub fn from_node(node: &OutboundNode) -> Self {
        let cfg = AnyTlsConfig::from_node(node);
        let transport: Arc<dyn Transport> = Arc::new(TlsTransport::over_tcp(cfg.tls.clone()));
        Self::with_transport(node.name.clone(), cfg, transport)
    }

    pub fn over_tls(name: impl Into<String>, config: AnyTlsConfig) -> Self {
        let transport: Arc<dyn Transport> = Arc::new(TlsTransport::over_tcp(config.tls.clone()));
        Self::with_transport(name, config, transport)
    }

    pub fn with_transport(
        name: impl Into<String>,
        config: AnyTlsConfig,
        transport: Arc<dyn Transport>,
    ) -> Self {
        Self {
            name: name.into(),
            config,
            transport,
            pool: Arc::new(StdMutex::new(Vec::new())),
        }
    }

    pub fn config(&self) -> &AnyTlsConfig {
        &self.config
    }

    pub async fn pooled_session_count(&self) -> usize {
        let Ok(mut pool) = self.pool.lock() else {
            return 0;
        };
        prune_pool(&mut pool, &self.config);
        pool.len()
    }

    /// Deterministically evict and drop all pooled AnyTLS sessions (triggers graceful shutdown).
    pub fn clear_pool(&self) -> usize {
        let Ok(mut pool) = self.pool.lock() else {
            return 0;
        };
        let count = pool.len();
        pool.clear();
        count
    }

    pub async fn send_heartbeat(&self) -> Result<usize, OutboundError> {
        let sessions = {
            let Ok(mut pool) = self.pool.lock() else {
                return Ok(0);
            };
            prune_pool(&mut pool, &self.config);
            pool.clone()
        };
        let mut sent = 0usize;
        for s in sessions {
            if s.send_heartbeat().await.is_ok() {
                sent += 1;
            }
        }
        Ok(sent)
    }

    async fn connect_pooled(&self, target: &TargetAddr) -> Result<BoxedStream, OutboundError> {
        let existing = {
            self.pool.lock().ok().and_then(|mut pool| {
                prune_pool(&mut pool, &self.config);
                pool.first().cloned()
            })
        };
        if let Some(session) = existing {
            match session.open_stream_checked(target).await {
                Ok(stream) => return Ok(stream),
                Err(AnyTlsOpenError::TargetRejected(msg)) => {
                    // P2-5: Target-side dial failure does NOT mean the pooled TLS session is broken.
                    return Err(OutboundError::HandshakeFailed(msg));
                }
                Err(AnyTlsOpenError::SessionBroken(_)) => {
                    if let Ok(mut pool) = self.pool.lock() {
                        pool.retain(|s| !Arc::ptr_eq(s, &session) && s.is_alive());
                    }
                }
            }
        }

        let fresh = AnyTlsSession::connect(self.transport.as_ref(), &self.config).await?;
        let res = fresh.open_stream_checked(target).await;
        match res {
            Ok(stream) => {
                if let Ok(mut pool) = self.pool.lock() {
                    prune_pool(&mut pool, &self.config);
                    if pool.len() < 4 {
                        pool.push(fresh);
                    }
                }
                Ok(stream)
            }
            Err(AnyTlsOpenError::TargetRejected(msg)) => {
                // Keep the healthy freshly authenticated session in the pool even on target error.
                if fresh.is_alive()
                    && let Ok(mut pool) = self.pool.lock()
                {
                    prune_pool(&mut pool, &self.config);
                    if pool.len() < 4 {
                        pool.push(fresh);
                    }
                }
                Err(OutboundError::HandshakeFailed(msg))
            }
            Err(AnyTlsOpenError::SessionBroken(err)) => Err(err),
        }
    }
}

impl Outbound for AnyTlsOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::AnyTls
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move { self.connect_pooled(target).await })
    }

    fn clear_session_pool(&self) -> usize {
        self.clear_pool()
    }
}

fn prune_pool(pool: &mut Vec<Arc<AnyTlsSession>>, cfg: &AnyTlsConfig) {
    pool.retain(|s| s.is_alive());
    let mut kept = 0usize;
    pool.retain(|s| {
        if !s.is_idle_expired(cfg.idle_session_timeout) || kept < cfg.min_idle_session {
            kept += 1;
            true
        } else {
            false
        }
    });
}

fn opt_any(opts: &BTreeMap<String, String>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| opts.get(*k)).cloned()
}

fn opt_u64_any(opts: &BTreeMap<String, String>, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|k| opts.get(*k))
        .and_then(|v| v.trim().parse::<u64>().ok())
}

fn is_truthy_any(opts: &BTreeMap<String, String>, keys: &[&str]) -> bool {
    keys.iter().any(|k| {
        opts.get(*k).is_some_and(|v| {
            let s = v.trim();
            s.eq_ignore_ascii_case("true") || s == "1" || s.eq_ignore_ascii_case("yes")
        })
    })
}
