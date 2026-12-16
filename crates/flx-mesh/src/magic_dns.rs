//! Embedded MagicDNS resolver (`<device-slug>.flx` + reverse PTR + RFC 1035 wire responder).
//!
//! Resolves trusted, connected devices immediately to their fixed `100.64.x.y` CGNAT IPv4
//! (enabling `ssh <device>.flx` / `ping <device>.flx`) and invalidates disconnected or
//! forgotten peers immediately. Rejects path/label/control injection strictly.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default MagicDNS top-level suffix (`<device-slug>.flx`).
pub const MAGIC_DNS_TLD: &str = "flx";
/// RFC 1035 maximum single DNS label length.
pub const MAX_DNS_LABEL_LEN: usize = 63;
/// RFC 1035 maximum FQDN length.
pub const MAX_FQDN_LEN: usize = 253;

const RESERVED_SLUGS: &[&str] = &["localhost", "flx", "magicdns", "in-addr", "arpa"];

/// Errors returned by `MagicDnsResolver` and slug normalization.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MagicDnsError {
    #[error("device name '{0}' cannot be normalized into a valid DNS label")]
    InvalidDeviceName(String),
    #[error("rejected unsafe path, label, or control injection in '{0}'")]
    LabelInjectionRejected(String),
    #[error("slug '{slug}' is already owned by peer '{owner_peer_id}'")]
    SlugConflict { slug: String, owner_peer_id: String },
    #[error("malformed DNS query packet: {0}")]
    MalformedDnsPacket(&'static str),
}

/// Active or suspended MagicDNS record for a trusted peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MagicDnsRecord {
    pub peer_id: String,
    pub slug: String,
    pub fqdn: String,
    pub virtual_ip: Ipv4Addr,
    pub reverse_ptr: String,
    pub connected: bool,
}

/// Resolved local route target for commands such as `ssh <device>.flx` or `ping <device>.flx`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MagicDnsRouteQuery {
    pub fqdn: String,
    pub slug: String,
    pub peer_id: String,
    pub target_ip: Ipv4Addr,
    pub reverse_ptr: String,
}

/// Strictly normalize a human device name into a safe RFC 1035 DNS label slug.
///
/// Rejects path traversal (`..`, `/`, `\`), DNS multi-label injection (`.`),
/// control/Unicode bidi characters, shell/URL metacharacters, and reserved names.
pub fn normalize_device_slug(raw_name: &str) -> Result<String, MagicDnsError> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return Err(MagicDnsError::InvalidDeviceName(raw_name.to_string()));
    }
    if trimmed.contains("..") {
        return Err(MagicDnsError::LabelInjectionRejected(raw_name.to_string()));
    }
    for ch in trimmed.chars() {
        if ch.is_control() || is_forbidden_bidi(ch) || !ch.is_ascii() {
            return Err(MagicDnsError::LabelInjectionRejected(raw_name.to_string()));
        }
        if matches!(
            ch,
            '.' | '/'
                | '\\'
                | ':'
                | ';'
                | '$'
                | '`'
                | '|'
                | '&'
                | '<'
                | '>'
                | '?'
                | '#'
                | '%'
                | '"'
                | '\''
                | '@'
        ) {
            return Err(MagicDnsError::LabelInjectionRejected(raw_name.to_string()));
        }
        if !(ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '-' | '_')) {
            return Err(MagicDnsError::LabelInjectionRejected(raw_name.to_string()));
        }
    }

    let mut slug = String::with_capacity(trimmed.len());
    let mut prev_dash = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() || slug.len() > MAX_DNS_LABEL_LEN {
        return Err(MagicDnsError::InvalidDeviceName(raw_name.to_string()));
    }
    if RESERVED_SLUGS.contains(&slug.as_str()) {
        return Err(MagicDnsError::InvalidDeviceName(slug));
    }
    Ok(slug)
}

const fn is_forbidden_bidi(ch: char) -> bool {
    matches!(
        ch,
        '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
    )
}

/// Format an IPv4 address into its RFC 1035 reverse PTR name (`d.c.b.a.in-addr.arpa`).
pub fn format_ipv4_ptr(ip: Ipv4Addr) -> String {
    let [a, b, c, d] = ip.octets();
    format!("{d}.{c}.{b}.{a}.in-addr.arpa")
}

/// Parse either an IPv4 literal (`100.64.1.2`) or a reverse PTR name (`2.1.64.100.in-addr.arpa`).
pub fn parse_ipv4_ptr(query: &str) -> Option<Ipv4Addr> {
    let q = query.trim().trim_end_matches('.').to_ascii_lowercase();
    if let Ok(ip) = q.parse::<Ipv4Addr>() {
        return Some(ip);
    }
    let prefix = q.strip_suffix(".in-addr.arpa")?;
    let mut parts = prefix.split('.');
    let d: u8 = parts.next()?.parse().ok()?;
    let c: u8 = parts.next()?.parse().ok()?;
    let b: u8 = parts.next()?.parse().ok()?;
    let a: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(Ipv4Addr::new(a, b, c, d))
}

/// Embedded MagicDNS resolver tracking trusted mesh peers and enforcing immediate invalidation
/// on disconnect or forget.
#[derive(Debug, Clone)]
pub struct MagicDnsResolver {
    tld: String,
    records_by_peer: BTreeMap<String, MagicDnsRecord>,
    peer_by_slug: BTreeMap<String, String>,
    peer_by_ip: BTreeMap<Ipv4Addr, String>,
}

impl Default for MagicDnsResolver {
    fn default() -> Self {
        Self::new()
    }
}

impl MagicDnsResolver {
    pub fn new() -> Self {
        Self::with_tld(MAGIC_DNS_TLD)
    }

    pub fn with_tld(tld: impl Into<String>) -> Self {
        let cleaned = tld.into().trim().trim_matches('.').to_ascii_lowercase();
        let valid_tld = !cleaned.is_empty()
            && cleaned.len() <= 128
            && cleaned.split('.').all(|lbl| {
                !lbl.is_empty()
                    && lbl.len() <= MAX_DNS_LABEL_LEN
                    && !lbl.starts_with('-')
                    && !lbl.ends_with('-')
                    && lbl.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            });
        let tld = if valid_tld {
            cleaned
        } else {
            MAGIC_DNS_TLD.to_string()
        };
        Self {
            tld,
            records_by_peer: BTreeMap::new(),
            peer_by_slug: BTreeMap::new(),
            peer_by_ip: BTreeMap::new(),
        }
    }

    pub fn tld(&self) -> &str {
        &self.tld
    }

    /// Register or update a trusted peer's `<device-slug>.flx` and reverse PTR records.
    pub fn register_trusted_peer(
        &mut self,
        peer_id: &str,
        device_name: &str,
        virtual_ip: Ipv4Addr,
        connected: bool,
    ) -> Result<MagicDnsRecord, MagicDnsError> {
        if peer_id.trim().is_empty() {
            return Err(MagicDnsError::InvalidDeviceName(device_name.to_string()));
        }
        let slug = normalize_device_slug(device_name)?;
        if let Some(owner) = self.peer_by_slug.get(&slug)
            && owner != peer_id
        {
            return Err(MagicDnsError::SlugConflict {
                slug,
                owner_peer_id: owner.clone(),
            });
        }
        if let Some(owner) = self.peer_by_ip.get(&virtual_ip)
            && owner != peer_id
        {
            return Err(MagicDnsError::SlugConflict {
                slug: virtual_ip.to_string(),
                owner_peer_id: owner.clone(),
            });
        }
        if let Some(prev) = self.records_by_peer.remove(peer_id) {
            self.peer_by_slug.remove(&prev.slug);
            self.peer_by_ip.remove(&prev.virtual_ip);
        }
        let fqdn = format!("{slug}.{}", self.tld);
        let reverse_ptr = format_ipv4_ptr(virtual_ip);
        let record = MagicDnsRecord {
            peer_id: peer_id.to_string(),
            slug: slug.clone(),
            fqdn,
            virtual_ip,
            reverse_ptr,
            connected,
        };
        self.peer_by_slug.insert(slug, peer_id.to_string());
        self.peer_by_ip.insert(virtual_ip, peer_id.to_string());
        self.records_by_peer
            .insert(peer_id.to_string(), record.clone());
        Ok(record)
    }

    /// Toggle peer connectivity. Disconnected peers immediately stop resolving in forward & PTR queries.
    pub fn set_peer_connected(&mut self, peer_id: &str, connected: bool) -> bool {
        let Some(rec) = self.records_by_peer.get_mut(peer_id) else {
            return false;
        };
        rec.connected = connected;
        true
    }

    /// Permanently remove a forgotten peer so its slug and reverse PTR immediately invalidate.
    pub fn forget_peer(&mut self, peer_id: &str) -> bool {
        let Some(prev) = self.records_by_peer.remove(peer_id) else {
            return false;
        };
        if self
            .peer_by_slug
            .get(&prev.slug)
            .is_some_and(|owner| owner == peer_id)
        {
            self.peer_by_slug.remove(&prev.slug);
        }
        if self
            .peer_by_ip
            .get(&prev.virtual_ip)
            .is_some_and(|owner| owner == peer_id)
        {
            self.peer_by_ip.remove(&prev.virtual_ip);
        }
        true
    }

    /// Resolve `<device>.flx` (or bare `<device>`) to its fixed `100.64.x.y` IPv4 if connected.
    pub fn resolve_a(&self, query: &str) -> Option<Ipv4Addr> {
        self.resolve_route(query).map(|r| r.target_ip)
    }

    /// Resolve local routing target for `ssh <device>.flx` / `ping <device>.flx`.
    pub fn resolve_route(&self, host: &str) -> Option<MagicDnsRouteQuery> {
        let slug = self.extract_query_slug(host)?;
        let peer_id = self.peer_by_slug.get(&slug)?;
        let rec = self.records_by_peer.get(peer_id)?;
        if !rec.connected {
            return None;
        }
        Some(MagicDnsRouteQuery {
            fqdn: rec.fqdn.clone(),
            slug: rec.slug.clone(),
            peer_id: rec.peer_id.clone(),
            target_ip: rec.virtual_ip,
            reverse_ptr: rec.reverse_ptr.clone(),
        })
    }

    /// Resolve a reverse PTR name (`d.c.b.a.in-addr.arpa`) or IPv4 string to `<device>.flx`.
    pub fn resolve_ptr(&self, query: &str) -> Option<String> {
        let ip = parse_ipv4_ptr(query)?;
        self.resolve_ptr_ip(ip)
    }

    /// Resolve a `100.64.x.y` IPv4 address to its active `<device>.flx` FQDN.
    pub fn resolve_ptr_ip(&self, ip: Ipv4Addr) -> Option<String> {
        let peer_id = self.peer_by_ip.get(&ip)?;
        let rec = self.records_by_peer.get(peer_id)?;
        if !rec.connected {
            return None;
        }
        Some(rec.fqdn.clone())
    }

    pub fn list_active(&self) -> Vec<MagicDnsRecord> {
        self.records_by_peer
            .values()
            .filter(|r| r.connected)
            .cloned()
            .collect()
    }

    fn extract_query_slug(&self, host: &str) -> Option<String> {
        let trimmed = host.trim().trim_end_matches('.');
        if trimmed.is_empty() || trimmed.len() > MAX_FQDN_LEN {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        let suffix = format!(".{}", self.tld);
        let label = lower.strip_suffix(&suffix).unwrap_or(&lower);
        // Reject any multi-label or injected query string strictly.
        if label.contains('.') {
            return None;
        }
        normalize_device_slug(label).ok()
    }
}
