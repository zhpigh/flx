//! Multi-candidate TCP resolution and concurrent failover dialing for `BootstrapResolver`.
//!
//! Combines clean UDP Bootstrap DNS (`223.5.5.5:53`, `119.29.29.29:53`) with system DNS under
//! strict SSRF filtering, caches winning IPs for 120s, and races candidates concurrently so a
//! single poisoned/blackhole IP never stalls node latency probes or TCP connections.

use std::future::Future;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_core::outbound::BoxedStream;
use flx_core::{OutboundError, TargetAddr, Transport};
use tokio::net::{TcpStream, lookup_host};
use tokio::sync::mpsc;

use super::bootstrap_dns::{BootstrapResolver, MAX_BOOTSTRAP_CANDIDATES};
use super::bootstrap_dns_wire::{is_public_domain, is_safe_bootstrap_ip, push_unique_ip};

const SYSTEM_DNS_GRACE: Duration = Duration::from_millis(150);

impl BootstrapResolver {
    /// Resolve deduplicated candidate `SocketAddr`s (capped at `MAX_BOOTSTRAP_CANDIDATES <= 8`).
    ///
    /// - IP literals (including `127.0.0.1` / `::1`) return directly for full loopback test compat.
    /// - Non-public hosts (e.g. `localhost`, `*.local`) use system `lookup_host` without external DNS.
    /// - Public domains prioritize the 120s cached preferred IP, then reuse the 120s resolved cache
    ///   or concurrently collect clean UDP Bootstrap DNS and SSRF-filtered system DNS candidates.
    pub async fn resolve_candidates(&self, host: &str, port: u16) -> Vec<SocketAddr> {
        let trimmed = host.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let unbracketed = trimmed
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(trimmed);
        if let Ok(ip) = unbracketed.parse::<IpAddr>() {
            return vec![SocketAddr::new(ip, port)];
        }

        if !is_public_domain(trimmed) {
            return query_local_system_dns(trimmed, port, self.query_timeout)
                .await
                .into_iter()
                .map(|ip| SocketAddr::new(ip, port))
                .collect();
        }

        let preferred = self.preferred_ip(trimmed);
        if let Some(cached_ips) = self.cached_candidates(trimmed) {
            return assemble_socket_addrs(preferred, cached_ips, port);
        }

        let merged = self.resolve_public_ips_fresh(trimmed, port).await;
        if !merged.is_empty() {
            self.record_candidates(trimmed, merged.clone());
        }
        assemble_socket_addrs(preferred, merged, port)
    }

    async fn resolve_public_ips_fresh(&self, host: &str, port: u16) -> Vec<IpAddr> {
        let boot_fut = self.query_bootstrap(host);
        let sys_fut = query_safe_system_dns(host, port, self.query_timeout);
        tokio::pin!(boot_fut);
        tokio::pin!(sys_fut);

        let (boot_ips, sys_ips) = tokio::select! {
            b = &mut boot_fut => {
                let grace = if b.is_empty() {
                    self.query_timeout
                } else {
                    SYSTEM_DNS_GRACE.min(self.query_timeout)
                };
                let s = tokio::time::timeout(grace, &mut sys_fut)
                    .await
                    .unwrap_or_default();
                (b, s)
            }
            s = &mut sys_fut => {
                // Keep waiting for clean Bootstrap DNS up to `query_timeout` even when system DNS
                // answers fast, because poisoned DNS typically replies faster than clean resolvers.
                let b = boot_fut.await;
                (b, s)
            }
        };

        interleave_unique_ips(&boot_ips, &sys_ips, MAX_BOOTSTRAP_CANDIDATES)
    }

    /// Dial TCP to `(host, port)` by racing clean Bootstrap DNS + system DNS candidates concurrently.
    ///
    /// Hits the 120s preferred-IP cache first when warm; otherwise resolves candidates and races them
    /// concurrently, immediately recording the first winning IP and returning its pure TCP RTT.
    pub async fn dial_tcp(
        &self,
        host: &str,
        port: u16,
        timeout: Duration,
    ) -> Result<(TcpStream, SocketAddr, Duration), Error> {
        self.dial_tcp_inner(
            host,
            port,
            timeout,
            TcpStream::connect,
            || Error::new(ErrorKind::TimedOut, "tcp connect timeout"),
            |h, p| {
                Error::new(
                    ErrorKind::AddrNotAvailable,
                    format!("no reachable IP candidates for {h}:{p}"),
                )
            },
        )
        .await
    }

    /// Same concurrent multi-candidate TCP failover over an injectable `Transport` (used for real
    /// loopback-mapped failover tests without weakening SSRF filters).
    pub async fn dial_tcp_with_transport(
        &self,
        inner: Arc<dyn Transport>,
        host: &str,
        port: u16,
        timeout: Duration,
    ) -> Result<(BoxedStream, SocketAddr, Duration), OutboundError> {
        self.dial_tcp_inner(
            host,
            port,
            timeout,
            move |sa| {
                let transport = Arc::clone(&inner);
                async move { transport.dial(&TargetAddr::Socket(sa)).await }
            },
            || OutboundError::Io(Error::new(ErrorKind::TimedOut, "tcp connect timeout")),
            |h, p| {
                OutboundError::Io(Error::new(
                    ErrorKind::AddrNotAvailable,
                    format!("no reachable IP candidates for {h}:{p}"),
                ))
            },
        )
        .await
    }

    async fn dial_tcp_inner<S, E, F, Fut, FT, FN>(
        &self,
        host: &str,
        port: u16,
        timeout: Duration,
        connect_fn: F,
        timeout_err: FT,
        no_cand_err: FN,
    ) -> Result<(S, SocketAddr, Duration), E>
    where
        S: Send + 'static,
        E: Send + 'static,
        F: Fn(SocketAddr) -> Fut + Clone + Send + 'static,
        Fut: Future<Output = Result<S, E>> + Send + 'static,
        FT: Fn() -> E,
        FN: Fn(&str, u16) -> E,
    {
        let is_public = is_public_domain(host);
        let mut remaining_tcp = timeout;
        let mut tried_cached: Option<IpAddr> = None;
        let mut first_err: Option<E> = None;

        if is_public && let Some(cached_ip) = self.preferred_ip(host) {
            let fast_ms = ((timeout.as_millis() as u64) / 2).clamp(200, 1200);
            let fast_timeout = Duration::from_millis(fast_ms).min(timeout);
            let sa = SocketAddr::new(cached_ip, port);
            let started = Instant::now();
            match tokio::time::timeout(fast_timeout, connect_fn(sa)).await {
                Ok(Ok(stream)) => return Ok((stream, sa, started.elapsed())),
                Ok(Err(err)) => {
                    first_err = Some(err);
                    remaining_tcp = timeout.saturating_sub(started.elapsed());
                    self.invalidate_if_matches(host, cached_ip);
                    tried_cached = Some(cached_ip);
                }
                Err(_) => {
                    remaining_tcp = timeout.saturating_sub(started.elapsed());
                    self.invalidate_if_matches(host, cached_ip);
                    tried_cached = Some(cached_ip);
                }
            }
            if remaining_tcp.is_zero() {
                return Err(first_err.unwrap_or_else(timeout_err));
            }
        }

        let mut candidates = self.resolve_candidates(host, port).await;
        if let Some(skip_ip) = tried_cached {
            candidates.retain(|sa| sa.ip() != skip_ip);
            if candidates.is_empty() && is_public {
                self.invalidate_candidates(host);
                candidates = self.resolve_candidates(host, port).await;
                candidates.retain(|sa| sa.ip() != skip_ip);
            }
        }
        if candidates.is_empty() {
            return Err(first_err.unwrap_or_else(|| no_cand_err(host, port)));
        }

        match race_candidates(candidates, remaining_tcp, connect_fn).await {
            Ok((stream, sa, rtt)) => {
                if is_public && is_safe_bootstrap_ip(sa.ip()) {
                    self.record_success(host, sa.ip());
                }
                Ok((stream, sa, rtt))
            }
            Err(Some(err)) => Err(err),
            Err(None) => Err(timeout_err()),
        }
    }
}

async fn race_candidates<S, E, F, Fut>(
    candidates: Vec<SocketAddr>,
    timeout: Duration,
    connect_fn: F,
) -> Result<(S, SocketAddr, Duration), Option<E>>
where
    S: Send + 'static,
    E: Send + 'static,
    F: Fn(SocketAddr) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = Result<S, E>> + Send + 'static,
{
    if candidates.len() == 1 {
        let sa = candidates[0];
        let started = Instant::now();
        return match tokio::time::timeout(timeout, connect_fn(sa)).await {
            Ok(Ok(stream)) => Ok((stream, sa, started.elapsed())),
            Ok(Err(err)) => Err(Some(err)),
            Err(_) => Err(None),
        };
    }

    struct AbortOnDrop(Vec<tokio::task::JoinHandle<()>>);
    impl Drop for AbortOnDrop {
        fn drop(&mut self) {
            for h in &self.0 {
                h.abort();
            }
        }
    }

    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut guard = AbortOnDrop(Vec::with_capacity(candidates.len()));
    for sa in candidates {
        let dial = connect_fn.clone();
        let tx = tx.clone();
        guard.0.push(flx_core::spawn_boxed(async move {
            let started = Instant::now();
            let res = match dial(sa).await {
                Ok(stream) => Ok((stream, sa, started.elapsed())),
                Err(err) => Err(err),
            };
            let _ = tx.send(res);
        }));
    }
    drop(tx);

    let deadline = tokio::time::Instant::now() + timeout;
    let mut last_err = None;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(None);
        }
        match tokio::time::timeout(remaining, rx.recv()).await {
            Ok(Some(Ok(win))) => return Ok(win),
            Ok(Some(Err(err))) => last_err = Some(err),
            Ok(None) => return Err(last_err),
            Err(_) => return Err(None),
        }
    }
}

async fn query_safe_system_dns(host: &str, port: u16, timeout: Duration) -> Vec<IpAddr> {
    let mut ips = Vec::new();
    if let Ok(Ok(addrs)) = tokio::time::timeout(timeout, lookup_host((host, port))).await {
        for sa in addrs {
            if ips.len() >= MAX_BOOTSTRAP_CANDIDATES {
                break;
            }
            if is_safe_bootstrap_ip(sa.ip()) {
                push_unique_ip(&mut ips, sa.ip());
            }
        }
    }
    ips
}

async fn query_local_system_dns(host: &str, port: u16, timeout: Duration) -> Vec<IpAddr> {
    let mut ips = Vec::new();
    if let Ok(Ok(addrs)) = tokio::time::timeout(timeout, lookup_host((host, port))).await {
        for sa in addrs {
            if ips.len() >= MAX_BOOTSTRAP_CANDIDATES {
                break;
            }
            push_unique_ip(&mut ips, sa.ip());
        }
    }
    ips
}

fn interleave_unique_ips(primary: &[IpAddr], secondary: &[IpAddr], cap: usize) -> Vec<IpAddr> {
    let mut merged = Vec::with_capacity(cap);
    let max_len = primary.len().max(secondary.len());
    for idx in 0..max_len {
        if merged.len() >= cap {
            break;
        }
        if let Some(&ip) = primary.get(idx) {
            push_unique_ip(&mut merged, ip);
        }
        if merged.len() >= cap {
            break;
        }
        if let Some(&ip) = secondary.get(idx) {
            push_unique_ip(&mut merged, ip);
        }
    }
    merged
}

fn assemble_socket_addrs(
    preferred: Option<IpAddr>,
    resolved: Vec<IpAddr>,
    port: u16,
) -> Vec<SocketAddr> {
    let mut ips = Vec::with_capacity(MAX_BOOTSTRAP_CANDIDATES);
    if let Some(ip) = preferred {
        push_unique_ip(&mut ips, ip);
    }
    for ip in resolved {
        if ips.len() >= MAX_BOOTSTRAP_CANDIDATES {
            break;
        }
        push_unique_ip(&mut ips, ip);
    }
    ips.into_iter()
        .map(|ip| SocketAddr::new(ip, port))
        .collect()
}
