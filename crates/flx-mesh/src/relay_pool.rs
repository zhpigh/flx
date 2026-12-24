//! Configurable + default global public relay pool (`RelayPool`) with trust-circle public
//! node auto-fallback so users can pair & connect cross-border with zero manual relay config.

use std::io::{Error, ErrorKind};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::pairing::validate_relay_url;

/// Classification of a relay pool entry (determines preference order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayEndpointKind {
    /// Explicitly configured by the user.
    UserConfigured,
    /// Public-IP peer inside the user's sovereign trust circle (zero third-party cost).
    TrustCirclePublicNode,
    /// Built-in default global public relay pool for zero-config cross-border fallback.
    DefaultPublicPool,
}

/// Single relay endpoint tracked inside `RelayPool`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayPoolEntry {
    pub url: String,
    pub region: String,
    pub kind: RelayEndpointKind,
    pub priority: u8,
    pub last_rtt_ms: Option<u32>,
    pub healthy: bool,
    pub consecutive_failures: u32,
}

/// Built-in default global public relay endpoints (443 TLS camouflage).
pub const DEFAULT_PUBLIC_RELAY_URLS: &[(&str, &str)] = &[
    ("tls://relay-global.flx.network:443", "global-anycast"),
    ("tls://relay-ap.flx.network:443", "asia-pacific"),
    ("tls://relay-us.flx.network:443", "north-america"),
    ("tls://relay-eu.flx.network:443", "europe"),
];

/// Tier 4 relay pool combining user-configured relays, trust-circle public nodes,
/// and the built-in default global public relay cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayPool {
    entries: Vec<RelayPoolEntry>,
}

impl Default for RelayPool {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl RelayPool {
    /// Create an empty relay pool (for custom/deterministic test topologies).
    pub fn empty() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Create a relay pool pre-populated with built-in global public relays.
    pub fn with_defaults() -> Self {
        let mut pool = Self::empty();
        for (idx, &(url, region)) in DEFAULT_PUBLIC_RELAY_URLS.iter().enumerate() {
            pool.entries.push(RelayPoolEntry {
                url: url.to_string(),
                region: region.to_string(),
                kind: RelayEndpointKind::DefaultPublicPool,
                priority: idx as u8,
                last_rtt_ms: None,
                healthy: true,
                consecutive_failures: 0,
            });
        }
        pool
    }

    /// Add a user-configured relay URL (highest preference).
    pub fn add_custom_relay(
        &mut self,
        url: impl Into<String>,
        region: impl Into<String>,
    ) -> Result<(), Error> {
        self.upsert_entry(url.into(), region.into(), RelayEndpointKind::UserConfigured)
    }

    /// Remove all user-configured custom relays so the pool falls back to automatic selection.
    pub fn clear_custom_relays(&mut self) {
        self.entries
            .retain(|e| e.kind != RelayEndpointKind::UserConfigured);
    }

    /// Return the primary user-configured custom relay URL, if any.
    pub fn custom_relay_url(&self) -> Option<String> {
        self.entries
            .iter()
            .find(|e| e.kind == RelayEndpointKind::UserConfigured)
            .map(|e| e.url.clone())
    }

    /// Register a trust-circle peer with a public endpoint for automatic zero-cost fallback.
    pub fn register_trust_circle_node(
        &mut self,
        url: impl Into<String>,
        region: impl Into<String>,
    ) -> Result<(), Error> {
        self.upsert_entry(
            url.into(),
            region.into(),
            RelayEndpointKind::TrustCirclePublicNode,
        )
    }

    fn upsert_entry(
        &mut self,
        url: String,
        region: String,
        kind: RelayEndpointKind,
    ) -> Result<(), Error> {
        validate_relay_url(&url).map_err(|e| Error::new(ErrorKind::InvalidInput, e.to_string()))?;
        if let Some(existing) = self.entries.iter_mut().find(|e| e.url == url) {
            existing.region = region;
            existing.kind = kind;
            existing.healthy = true;
            existing.consecutive_failures = 0;
            return Ok(());
        }
        let priority = self.entries.len().min(u8::MAX as usize) as u8;
        self.entries.push(RelayPoolEntry {
            url,
            region,
            kind,
            priority,
            last_rtt_ms: None,
            healthy: true,
            consecutive_failures: 0,
        });
        Ok(())
    }

    /// Record the outcome of a live relay reachability/RTT probe.
    pub fn record_probe_result(&mut self, url: &str, rtt_ms: Result<u32, ()>) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.url == url) {
            match rtt_ms {
                Ok(rtt) => {
                    entry.healthy = true;
                    entry.consecutive_failures = 0;
                    entry.last_rtt_ms = Some(rtt);
                }
                Err(()) => {
                    entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
                    if entry.consecutive_failures >= 2 {
                        entry.healthy = false;
                    }
                }
            }
        }
    }

    /// Return candidates ordered by:
    /// 1. Healthy before unhealthy,
    /// 2. `UserConfigured > TrustCirclePublicNode > DefaultPublicPool`,
    /// 3. Lowest measured RTT, then static priority.
    pub fn ranked_candidates(&self) -> Vec<RelayPoolEntry> {
        let mut list = self.entries.clone();
        flx_core::compact_sort_by_key(&mut list, |e| {
            (
                !e.healthy,
                e.kind,
                e.last_rtt_ms.unwrap_or(u32::MAX),
                e.priority,
            )
        });
        list
    }

    /// Select the highest-ranked relay entry for zero-config pairing or Tier 4 fallback.
    pub fn select_best_relay(&self) -> Option<RelayPoolEntry> {
        self.ranked_candidates().into_iter().next()
    }

    /// Convenience helper returning the best relay URL string for zero-config `pair.create`.
    pub fn select_pairing_relay_url(&self) -> Option<String> {
        self.select_best_relay().map(|e| e.url)
    }

    pub fn entries(&self) -> &[RelayPoolEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Extract `host:port` from a validated relay URL (`tcp://`, `tls://`, `https://`, `wss://`, `http://`, `ws://`).
pub fn extract_relay_host_port(url: &str) -> Result<(String, u16), Error> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "missing relay URL scheme"))?;
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    let default_port: u16 = match scheme {
        "https" | "wss" | "tls" => 443,
        "http" | "ws" => 80,
        _ => 443,
    };
    if let Some(inner) = authority.strip_prefix('[') {
        let (v6, after) = inner
            .split_once(']')
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "unclosed IPv6 relay host"))?;
        let port = if let Some(ps) = after.strip_prefix(':') {
            ps.parse::<u16>()
                .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid relay port"))?
        } else {
            default_port
        };
        return Ok((v6.to_string(), port));
    }
    if let Some((h, ps)) = authority.rsplit_once(':')
        && let Ok(port) = ps.parse::<u16>()
    {
        return Ok((h.to_string(), port));
    }
    Ok((authority.to_string(), default_port))
}

/// Perform a real TCP reachability probe against a relay URL and return measured RTT in ms.
pub async fn probe_relay_tcp_rtt(url: &str, wait: Duration) -> Result<u32, Error> {
    let (host, port) = extract_relay_host_port(url)?;
    let started = Instant::now();
    let stream = timeout(wait, TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "relay TCP probe timed out"))??;
    drop(stream);
    Ok(started.elapsed().as_millis() as u32)
}
