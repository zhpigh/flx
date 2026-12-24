//! GeoIP/GeoSite persistence, SHA-256 verification, CIDR/domain validation, and OOM-guarded I/O.

use std::net::IpAddr;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::{
    ConfigError, backup_path_for, is_permission_refusal, path_exists_nofollow,
    read_regular_file_nofollow_bounded, sanitize_control_text,
    write_atomic_restricted_file_checked,
};
use crate::routing::geosite::{GeoPackSnapshot, GeoPackSource};

/// Hard pre-read file size cap (`meta.len()`) for GeoIP/GeoSite rule packs (8 MiB OOM guard).
pub const MAX_GEO_PACK_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum combined CIDR + domain entries permitted in a single rule pack.
pub const MAX_GEO_PACK_ENTRIES: usize = 65_536;
/// Maximum distinct Geo tags permitted in a single rule pack.
pub const MAX_GEO_TAGS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedCidr {
    pub raw: String,
    pub net: IpAddr,
    pub prefix: u8,
    pub tag: String,
}

#[derive(Debug, Serialize)]
struct PersistedGeoPackOut<'a> {
    version: u32,
    pack_version: &'a str,
    updated_at_unix_secs: u64,
    payload_sha256: &'a str,
    geoip_cidrs: Vec<GeoCidrDtoRef<'a>>,
    geosite_domains: Vec<GeoDomainDtoRef<'a>>,
}

#[derive(Debug, Serialize)]
struct GeoCidrDtoRef<'a> {
    cidr: &'a str,
    tag: &'a str,
}

#[derive(Debug, Serialize)]
struct GeoDomainDtoRef<'a> {
    suffix: &'a str,
    tag: &'a str,
}

#[derive(Debug)]
pub(crate) struct UntrustedGeoPackDto {
    #[allow(dead_code)]
    pub version: u32,
    pub pack_version: String,
    pub updated_at_unix_secs: u64,
    pub payload_sha256: String,
    pub geoip_cidrs: Vec<UntrustedGeoCidrDto>,
    pub geosite_domains: Vec<UntrustedGeoDomainDto>,
}

#[derive(Debug)]
pub(crate) struct UntrustedGeoCidrDto {
    pub cidr: String,
    pub tag: String,
}

#[derive(Debug)]
pub(crate) struct UntrustedGeoDomainDto {
    pub suffix: String,
    pub tag: String,
}

pub(crate) fn parse_untrusted_geo_dto(raw: &[u8]) -> Result<UntrustedGeoPackDto, ConfigError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    let obj = crate::JsonObj::from_value(&val, false)
        .map_err(|e| ConfigError::ParseError(e.to_string()))?;
    let version = obj
        .req_u32("version")
        .map_err(|e| ConfigError::ParseError(e.to_string()))?;
    if version != 1 {
        return Err(ConfigError::ParseError(format!(
            "unsupported geo pack schema version {version}"
        )));
    }
    let pack_version = obj
        .req_str("pack_version")
        .map_err(|e| ConfigError::ParseError(e.to_string()))?;
    let updated_at_unix_secs = obj
        .opt_u64("updated_at_unix_secs")
        .map_err(|e| ConfigError::ParseError(e.to_string()))?
        .unwrap_or(0);
    let payload_sha256 = obj
        .req_str("payload_sha256")
        .map_err(|e| ConfigError::ParseError(e.to_string()))?;
    let mut geoip_cidrs = Vec::new();
    if let Some(arr) = obj
        .opt_array("geoip_cidrs")
        .map_err(|e| ConfigError::ParseError(e.to_string()))?
    {
        for item in arr {
            let o = crate::JsonObj::from_value(item, false)
                .map_err(|e| ConfigError::ParseError(e.to_string()))?;
            geoip_cidrs.push(UntrustedGeoCidrDto {
                cidr: o
                    .req_str("cidr")
                    .map_err(|e| ConfigError::ParseError(e.to_string()))?,
                tag: o
                    .req_str("tag")
                    .map_err(|e| ConfigError::ParseError(e.to_string()))?,
            });
        }
    }
    let mut geosite_domains = Vec::new();
    if let Some(arr) = obj
        .opt_array("geosite_domains")
        .map_err(|e| ConfigError::ParseError(e.to_string()))?
    {
        for item in arr {
            let o = crate::JsonObj::from_value(item, false)
                .map_err(|e| ConfigError::ParseError(e.to_string()))?;
            geosite_domains.push(UntrustedGeoDomainDto {
                suffix: o
                    .req_str("suffix")
                    .map_err(|e| ConfigError::ParseError(e.to_string()))?,
                tag: o
                    .req_str("tag")
                    .map_err(|e| ConfigError::ParseError(e.to_string()))?,
            });
        }
    }
    Ok(UntrustedGeoPackDto {
        version,
        pack_version,
        updated_at_unix_secs,
        payload_sha256,
        geoip_cidrs,
        geosite_domains,
    })
}

fn is_valid_geo_pack_bytes(raw: &[u8]) -> bool {
    GeoPackSnapshot::from_verified_bytes(raw, None, GeoPackSource::Disk, false).is_ok()
}

/// Atomically persist a verified GeoIP/GeoSite pack (`0600` + `O_NOFOLLOW` + `.bak` rotation).
pub fn save_geo_pack_atomic(path: &Path, snap: &GeoPackSnapshot) -> Result<(), ConfigError> {
    let bytes = snap.to_canonical_json_bytes()?;
    write_atomic_restricted_file_checked(path, &bytes, is_valid_geo_pack_bytes)
}

/// Load a GeoIP/GeoSite pack with pre-read `meta.len()` OOM guard, SHA-256 check, and `.bak` recovery.
pub fn load_geo_pack_with_recovery(
    path: &Path,
    expected_sha256: Option<&str>,
) -> Result<Option<GeoPackSnapshot>, ConfigError> {
    let bak = backup_path_for(path);
    if !path_exists_nofollow(path) {
        if path_exists_nofollow(&bak) {
            let raw = read_regular_file_nofollow_bounded(&bak, MAX_GEO_PACK_BYTES)?;
            let snap = GeoPackSnapshot::from_verified_bytes(
                &raw,
                expected_sha256,
                GeoPackSource::DiskBakRecovered,
                true,
            )?;
            return Ok(Some(snap));
        }
        return Ok(None);
    }
    let primary_res =
        read_regular_file_nofollow_bounded(path, MAX_GEO_PACK_BYTES).and_then(|raw| {
            GeoPackSnapshot::from_verified_bytes(&raw, expected_sha256, GeoPackSource::Disk, false)
        });
    match primary_res {
        Ok(snap) => Ok(Some(snap)),
        Err(primary_err) => {
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
                && let Ok(raw_bak) = read_regular_file_nofollow_bounded(&bak, MAX_GEO_PACK_BYTES)
                && let Ok(snap_bak) = GeoPackSnapshot::from_verified_bytes(
                    &raw_bak,
                    expected_sha256,
                    GeoPackSource::DiskBakRecovered,
                    true,
                )
            {
                return Ok(Some(snap_bak));
            }
            Err(primary_err)
        }
    }
}

pub(crate) fn validate_geo_tag(raw: &str) -> Result<String, ConfigError> {
    let (clean, _) = sanitize_control_text(raw);
    let upper = clean.to_ascii_uppercase();
    if upper.is_empty()
        || upper.len() > 32
        || !upper
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Err(ConfigError::ParseError(format!("invalid geo tag '{raw}'")));
    }
    Ok(upper)
}

pub(crate) fn validate_geo_domain(raw: &str) -> Result<String, ConfigError> {
    let (clean, _) = sanitize_control_text(raw);
    let norm = clean.trim_matches('.').to_ascii_lowercase();
    if norm.is_empty()
        || norm.len() > 253
        || norm.bytes().any(|b| {
            !(b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_'))
        })
    {
        return Err(ConfigError::ParseError(format!(
            "invalid geosite domain '{raw}'"
        )));
    }
    Ok(norm)
}

pub(crate) fn parse_cidr(raw: &str, tag: &str) -> Result<ParsedCidr, ConfigError> {
    let (ip_s, pfx_s) = raw
        .trim()
        .split_once('/')
        .ok_or_else(|| ConfigError::ParseError(format!("invalid CIDR '{raw}'")))?;
    let ip: IpAddr = ip_s
        .parse()
        .map_err(|_| ConfigError::ParseError(format!("invalid IP in CIDR '{raw}'")))?;
    let prefix: u8 = pfx_s
        .parse()
        .map_err(|_| ConfigError::ParseError(format!("invalid prefix in CIDR '{raw}'")))?;
    let max_bits = match ip {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    };
    if prefix > max_bits {
        return Err(ConfigError::ParseError(format!(
            "CIDR prefix out of range in '{raw}'"
        )));
    }
    Ok(ParsedCidr {
        raw: format!("{ip}/{prefix}"),
        net: ip,
        prefix,
        tag: tag.to_string(),
    })
}

pub(crate) fn cidr_contains(net: IpAddr, prefix: u8, ip: IpAddr) -> bool {
    match (net, ip) {
        (IpAddr::V4(n), IpAddr::V4(t)) => {
            let mask = if prefix == 0 {
                0u32
            } else {
                !0u32 << (32 - prefix)
            };
            (u32::from(n) & mask) == (u32::from(t) & mask)
        }
        (IpAddr::V6(n), IpAddr::V6(t)) => {
            let mask = if prefix == 0 {
                0u128
            } else {
                !0u128 << (128 - prefix)
            };
            (u128::from(n) & mask) == (u128::from(t) & mask)
        }
        _ => false,
    }
}

pub(crate) fn compute_canonical_pack_sha256(
    pack_version: &str,
    cidrs: &[ParsedCidr],
    domains: &[(String, String)],
) -> String {
    let mut h = Sha256::new();
    h.update(b"flx-geopack-v1:");
    h.update(pack_version.as_bytes());
    h.update(b"\n");
    for c in cidrs {
        h.update(b"C:");
        h.update(c.raw.as_bytes());
        h.update(b"=");
        h.update(c.tag.as_bytes());
        h.update(b"\n");
    }
    for (d, t) in domains {
        h.update(b"D:");
        h.update(d.as_bytes());
        h.update(b"=");
        h.update(t.as_bytes());
        h.update(b"\n");
    }
    hex_lower(&h.finalize())
}

pub(crate) fn serialize_pack_json(
    pack_version: &str,
    updated_at_unix_secs: u64,
    payload_sha256: &str,
    cidrs: &[ParsedCidr],
    domains: &[(String, String)],
) -> Result<Vec<u8>, ConfigError> {
    let out = PersistedGeoPackOut {
        version: 1,
        pack_version,
        updated_at_unix_secs,
        payload_sha256,
        geoip_cidrs: cidrs
            .iter()
            .map(|c| GeoCidrDtoRef {
                cidr: &c.raw,
                tag: &c.tag,
            })
            .collect(),
        geosite_domains: domains
            .iter()
            .map(|(s, t)| GeoDomainDtoRef { suffix: s, tag: t })
            .collect(),
    };
    Ok(crate::to_pretty_json_vec(&out)?)
}

fn hex_lower(bytes: &[u8]) -> String {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(LUT[(b >> 4) as usize] as char);
        s.push(LUT[(b & 0x0f) as usize] as char);
    }
    s
}

pub(crate) fn constant_time_hex_eq(a: &str, b: &str) -> bool {
    if a.len() != 64 || b.len() != 64 {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.as_bytes().iter().zip(b.as_bytes().iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
