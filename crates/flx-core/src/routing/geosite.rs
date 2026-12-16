//! Safe GeoIP/GeoSite rule-pack snapshot & hot-swap store with SHA-256 verification,
//! pre-read `meta.len()` OOM guard, RSI #06 `Serialize`-only status views, and `0600` `.bak` persistence.

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;

use crate::config::{ConfigError, sanitize_control_text};
use crate::routing::geosite_io::{
    ParsedCidr, cidr_contains, compute_canonical_pack_sha256, constant_time_hex_eq, parse_cidr,
    parse_untrusted_geo_dto, serialize_pack_json, validate_geo_domain, validate_geo_tag,
};

pub use crate::routing::geosite_io::{
    MAX_GEO_PACK_BYTES, MAX_GEO_PACK_ENTRIES, MAX_GEO_TAGS, load_geo_pack_with_recovery,
    save_geo_pack_atomic,
};

/// Provenance of the active GeoIP/GeoSite pack (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GeoPackSource {
    Builtin,
    Disk,
    DiskBakRecovered,
}

impl GeoPackSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Disk => "disk",
            Self::DiskBakRecovered => "disk_bak_recovered",
        }
    }
}

/// Read-only status view returned by `rules.geosite_status` (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GeoPackStatusView {
    pub loaded: bool,
    pub source: GeoPackSource,
    pub pack_version: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub max_bytes_limit: u64,
    pub geoip_cidr_count: usize,
    pub geosite_domain_count: usize,
    pub tags: Vec<String>,
    pub updated_at_unix_secs: u64,
    pub recovered_from_backup: bool,
    pub integrity_verified: bool,
}

/// Immutable, integrity-verified GeoIP/GeoSite snapshot safe for zero-lock-contention hot-swap.
#[derive(Debug, Clone)]
pub struct GeoPackSnapshot {
    pub pack_version: String,
    pub updated_at_unix_secs: u64,
    pub sha256: String,
    pub size_bytes: u64,
    pub source: GeoPackSource,
    pub recovered_from_backup: bool,
    pub(crate) cidrs: Vec<ParsedCidr>,
    pub(crate) domains: Vec<(String, String)>,
    pub(crate) tags: Vec<String>,
}

impl GeoPackSnapshot {
    /// Built-in verified starter GeoIP/GeoSite rule bundle.
    pub fn builtin() -> Self {
        let cidrs = [
            ("10.0.0.0/8", "PRIVATE"),
            ("127.0.0.0/8", "PRIVATE"),
            ("172.16.0.0/12", "PRIVATE"),
            ("192.168.0.0/16", "PRIVATE"),
            ("1.1.1.0/24", "US"),
            ("8.8.8.0/24", "US"),
            ("114.114.114.0/24", "CN"),
            ("223.5.5.0/24", "CN"),
            ("119.29.29.0/24", "CN"),
            ("133.0.0.0/8", "JP"),
            ("103.21.244.0/22", "SG"),
            ("185.0.0.0/8", "EU"),
            ("2400:3200::/32", "CN"),
            ("2606:4700::/32", "US"),
        ];
        let domains = [
            ("cn", "CN"),
            ("qq.com", "CN"),
            ("baidu.com", "CN"),
            ("aliyun.com", "CN"),
            ("bilibili.com", "CN"),
            ("github.com", "GLOBAL"),
            ("google.com", "GLOBAL"),
            ("openai.com", "AI"),
            ("anthropic.com", "AI"),
            ("googleapis.com", "AI"),
        ];
        Self::build_verified(
            "builtin-v1",
            0,
            &cidrs,
            &domains,
            GeoPackSource::Builtin,
            false,
        )
        .expect("builtin geo pack must be valid")
    }

    /// Construct a verified snapshot from raw `(cidr, tag)` and `(domain_suffix, tag)` slices.
    pub fn build_verified(
        pack_version: &str,
        updated_at_unix_secs: u64,
        cidrs_in: &[(&str, &str)],
        domains_in: &[(&str, &str)],
        source: GeoPackSource,
        recovered_from_backup: bool,
    ) -> Result<Self, ConfigError> {
        let (clean_ver, _) = sanitize_control_text(pack_version);
        if clean_ver.is_empty() || clean_ver.len() > 64 {
            return Err(ConfigError::ParseError(
                "geo pack version must be 1..=64 printable bytes".to_string(),
            ));
        }
        if cidrs_in.len().saturating_add(domains_in.len()) > MAX_GEO_PACK_ENTRIES {
            return Err(ConfigError::ParseError(
                "geo pack entry count exceeds limit".to_string(),
            ));
        }

        let mut cidrs = Vec::with_capacity(cidrs_in.len());
        let mut tag_set = BTreeSet::new();
        for &(raw_cidr, raw_tag) in cidrs_in {
            let tag = validate_geo_tag(raw_tag)?;
            let parsed = parse_cidr(raw_cidr, &tag)?;
            tag_set.insert(tag);
            cidrs.push(parsed);
        }
        let mut domains = Vec::with_capacity(domains_in.len());
        for &(raw_dom, raw_tag) in domains_in {
            let tag = validate_geo_tag(raw_tag)?;
            let suffix = validate_geo_domain(raw_dom)?;
            tag_set.insert(tag.clone());
            domains.push((suffix, tag));
        }
        if tag_set.len() > MAX_GEO_TAGS {
            return Err(ConfigError::ParseError(
                "geo pack tag count exceeds limit".to_string(),
            ));
        }
        crate::compact_sort_by(&mut cidrs, |a, b| {
            a.raw.cmp(&b.raw).then_with(|| a.tag.cmp(&b.tag))
        });
        cidrs.dedup_by(|a, b| a.raw == b.raw && a.tag == b.tag);
        crate::compact_sort(&mut domains);
        domains.dedup();

        let sha256 = compute_canonical_pack_sha256(&clean_ver, &cidrs, &domains);
        let serialized =
            serialize_pack_json(&clean_ver, updated_at_unix_secs, &sha256, &cidrs, &domains)?;
        let size_bytes = serialized.len() as u64;
        if size_bytes > MAX_GEO_PACK_BYTES {
            return Err(ConfigError::Io(Error::new(
                ErrorKind::InvalidData,
                "serialized geo pack exceeds MAX_GEO_PACK_BYTES",
            )));
        }

        Ok(Self {
            pack_version: clean_ver,
            updated_at_unix_secs,
            sha256,
            size_bytes,
            source,
            recovered_from_backup,
            cidrs,
            domains,
            tags: tag_set.into_iter().collect(),
        })
    }

    /// Parse & verify raw JSON bytes with strict SHA-256 verification and size cap.
    pub fn from_verified_bytes(
        raw: &[u8],
        expected_sha256: Option<&str>,
        source: GeoPackSource,
        recovered_from_backup: bool,
    ) -> Result<Self, ConfigError> {
        if raw.len() as u64 > MAX_GEO_PACK_BYTES {
            return Err(ConfigError::Io(Error::new(
                ErrorKind::InvalidData,
                format!(
                    "geo pack size {} exceeds cap {} bytes",
                    raw.len(),
                    MAX_GEO_PACK_BYTES
                ),
            )));
        }
        let dto = parse_untrusted_geo_dto(raw)?;
        let cidrs_ref: Vec<(&str, &str)> = dto
            .geoip_cidrs
            .iter()
            .map(|e| (e.cidr.as_str(), e.tag.as_str()))
            .collect();
        let domains_ref: Vec<(&str, &str)> = dto
            .geosite_domains
            .iter()
            .map(|e| (e.suffix.as_str(), e.tag.as_str()))
            .collect();
        let mut snap = Self::build_verified(
            &dto.pack_version,
            dto.updated_at_unix_secs,
            &cidrs_ref,
            &domains_ref,
            source,
            recovered_from_backup,
        )?;
        snap.size_bytes = raw.len() as u64;
        let declared = dto.payload_sha256.trim().to_ascii_lowercase();
        if !constant_time_hex_eq(&declared, &snap.sha256) {
            return Err(ConfigError::Io(Error::new(
                ErrorKind::InvalidData,
                "geo pack SHA-256 integrity mismatch",
            )));
        }
        if let Some(exp) = expected_sha256 {
            let norm_exp = exp.trim().to_ascii_lowercase();
            if !constant_time_hex_eq(&norm_exp, &snap.sha256) {
                return Err(ConfigError::Io(Error::new(
                    ErrorKind::InvalidData,
                    "geo pack does not match expected SHA-256 digest",
                )));
            }
        }
        Ok(snap)
    }

    pub fn to_canonical_json_bytes(&self) -> Result<Vec<u8>, ConfigError> {
        serialize_pack_json(
            &self.pack_version,
            self.updated_at_unix_secs,
            &self.sha256,
            &self.cidrs,
            &self.domains,
        )
    }

    /// Look up the most specific matching GeoIP tag for `ip`.
    pub fn lookup_ip(&self, ip: IpAddr) -> Option<&str> {
        let mut best: Option<(u8, &str)> = None;
        for entry in &self.cidrs {
            if cidr_contains(entry.net, entry.prefix, ip)
                && best.is_none_or(|(p, _)| entry.prefix >= p)
            {
                best = Some((entry.prefix, entry.tag.as_str()));
            }
        }
        best.map(|(_, tag)| tag)
    }

    /// Look up the most specific matching GeoSite tag for `domain`.
    pub fn lookup_domain(&self, domain: &str) -> Option<&str> {
        let norm = domain.trim().trim_matches('.').to_ascii_lowercase();
        if norm.is_empty() {
            return None;
        }
        let mut best: Option<(usize, &str)> = None;
        for (suffix, tag) in &self.domains {
            let matched = norm == *suffix
                || (norm.len() > suffix.len()
                    && norm.ends_with(suffix.as_str())
                    && norm.as_bytes()[norm.len() - suffix.len() - 1] == b'.');
            if matched && best.is_none_or(|(len, _)| suffix.len() >= len) {
                best = Some((suffix.len(), tag.as_str()));
            }
        }
        best.map(|(_, tag)| tag)
    }

    pub fn status_view(&self) -> GeoPackStatusView {
        GeoPackStatusView {
            loaded: true,
            source: self.source,
            pack_version: self.pack_version.clone(),
            sha256: self.sha256.clone(),
            size_bytes: self.size_bytes,
            max_bytes_limit: MAX_GEO_PACK_BYTES,
            geoip_cidr_count: self.cidrs.len(),
            geosite_domain_count: self.domains.len(),
            tags: self.tags.clone(),
            updated_at_unix_secs: self.updated_at_unix_secs,
            recovered_from_backup: self.recovered_from_backup,
            integrity_verified: true,
        }
    }
}

/// Thread-safe hot-reloadable GeoIP/GeoSite rule-pack store with atomic `0600` `.bak` persistence.
#[derive(Debug)]
pub struct GeoPackStore {
    active: RwLock<Arc<GeoPackSnapshot>>,
    path: Mutex<Option<PathBuf>>,
}

impl Default for GeoPackStore {
    fn default() -> Self {
        Self {
            active: RwLock::new(Arc::new(GeoPackSnapshot::builtin())),
            path: Mutex::new(None),
        }
    }
}

impl GeoPackStore {
    pub fn snapshot(&self) -> Arc<GeoPackSnapshot> {
        self.active
            .read()
            .map(|g| Arc::clone(&g))
            .unwrap_or_else(|_| Arc::new(GeoPackSnapshot::builtin()))
    }

    pub fn status_view(&self) -> GeoPackStatusView {
        self.snapshot().status_view()
    }

    pub fn set_path(&self, path: PathBuf) {
        if let Ok(mut g) = self.path.lock() {
            *g = Some(path);
        }
    }

    /// Load persisted GeoPack from disk (falling back to `.bak` on corruption/tamper) and activate.
    pub fn load_from_path_with_recovery(
        &self,
        path: &Path,
        expected_sha256: Option<&str>,
    ) -> Result<GeoPackStatusView, ConfigError> {
        self.set_path(path.to_path_buf());
        let Some(snap) = load_geo_pack_with_recovery(path, expected_sha256)? else {
            return Ok(self.status_view());
        };
        let view = snap.status_view();
        if let Ok(mut g) = self.active.write() {
            *g = Arc::new(snap);
        }
        Ok(view)
    }

    /// Verify SHA-256 + bounds, optionally persist atomically (`0600` `.bak`), then hot-swap.
    pub fn hot_reload_from_bytes(
        &self,
        raw: &[u8],
        expected_sha256: Option<&str>,
        persist: bool,
    ) -> Result<GeoPackStatusView, ConfigError> {
        let snap =
            GeoPackSnapshot::from_verified_bytes(raw, expected_sha256, GeoPackSource::Disk, false)?;
        if persist && let Some(path) = self.path.lock().ok().and_then(|g| g.clone()) {
            save_geo_pack_atomic(&path, &snap)?;
        }
        let view = snap.status_view();
        if let Ok(mut g) = self.active.write() {
            *g = Arc::new(snap);
        }
        Ok(view)
    }
}
