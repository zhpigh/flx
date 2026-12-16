//! Cryptographic key derivation and deterministic non-overlapping `100.64.<slot>.0/24`
//! subnet/host addressing for sovereign multi-circle hard isolation.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;

use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::circle::CircleError;
use crate::ipam::is_valid_cgnat_host_ip;
use crate::magic_dns::{MAGIC_DNS_TLD, normalize_device_slug};

/// Maximum length of a circle slug (`<slug>.flx`).
pub const MAX_CIRCLE_SLUG_LEN: usize = 32;
/// Minimum usable third octet slot in `100.64.<slot>.0/24` (`0` is reserved by CGNAT IPAM).
pub const MIN_CIRCLE_SUBNET_SLOT: u8 = 1;
/// Maximum usable third octet slot in `100.64.<slot>.0/24` (`255` is reserved).
pub const MAX_CIRCLE_SUBNET_SLOT: u8 = 254;
/// Reserved slot for the built-in `personal` circle (`100.64.1.0/24`).
pub const PERSONAL_CIRCLE_SLOT: u8 = 1;

const RESERVED_CIRCLE_SLUGS: &[&str] = &[
    "localhost",
    "flx",
    "magicdns",
    "in-addr",
    "arpa",
    "default",
    "all",
    "system",
    "root",
];

/// Zeroizing 32-byte local sovereign seed for circle key derivation (never logged or serialized).
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct CircleLocalSeed {
    bytes: [u8; 32],
}

impl std::fmt::Debug for CircleLocalSeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CircleLocalSeed([REDACTED])")
    }
}

impl CircleLocalSeed {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self { bytes }
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.bytes
    }
}

/// Zeroizing 32-byte per-circle cryptographic root secret (never serialized to RPC/views).
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct CircleRootKey {
    bytes: [u8; 32],
}

impl std::fmt::Debug for CircleRootKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CircleRootKey([REDACTED])")
    }
}

impl CircleRootKey {
    /// Derive a domain-separated circle root key from local node seed, `circle_id`, and fresh salt.
    pub fn derive(local_seed: &[u8; 32], circle_id: &str, salt: &[u8; 32]) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"flx-circle-root-key-v1:");
        hasher.update(local_seed);
        hasher.update(&[0u8]);
        hasher.update(circle_id.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(salt);
        Self {
            bytes: *hasher.finalize().as_bytes(),
        }
    }

    /// Derive the public non-secret identifier (`root_key_id`) for this circle.
    pub fn root_key_id(&self, circle_id: &str) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"flx-circle-key-id-v1:");
        hasher.update(&self.bytes);
        hasher.update(&[0u8]);
        hasher.update(circle_id.as_bytes());
        let digest = hasher.finalize();
        encode_hex_lower(&digest.as_bytes()[..16])
    }

    /// Derive a domain-separated per-circle pairing fingerprint (never shared across circles).
    pub fn pair_code_id(&self, circle_id: &str) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"flx-circle-pair-id-v1:");
        hasher.update(&self.bytes);
        hasher.update(&[0u8]);
        hasher.update(circle_id.as_bytes());
        let digest = hasher.finalize();
        encode_hex_lower(&digest.as_bytes()[..8])
    }

    /// Compute a keyed BLAKE3 authentication tag bound strictly to `(self, circle_id, payload)`.
    pub fn authenticate_frame(&self, circle_id: &str, payload: &[u8]) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new_keyed(&self.bytes);
        hasher.update(b"flx-circle-frame-v1:");
        hasher.update(circle_id.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(payload);
        *hasher.finalize().as_bytes()
    }

    /// Verify a keyed BLAKE3 authentication tag in constant time.
    pub fn verify_frame(&self, circle_id: &str, payload: &[u8], mac: &[u8; 32]) -> bool {
        let expected = self.authenticate_frame(circle_id, payload);
        let mut diff = 0u8;
        for (a, b) in expected.iter().zip(mac.iter()) {
            diff |= a ^ b;
        }
        diff == 0
    }
}

/// Generate 32 OS-entropy bytes for circle key derivation (fail-closed on CSPRNG failure).
pub fn generate_entropy_32() -> Result<[u8; 32], CircleError> {
    generate_entropy_32_with(|buf| getrandom::fill(buf).map_err(|e| e.to_string()))
}

/// Fail-closed 32-byte entropy generator accepting a CSPRNG provider (testable without mocks).
pub fn generate_entropy_32_with<F>(fill: F) -> Result<[u8; 32], CircleError>
where
    F: FnOnce(&mut [u8; 32]) -> Result<(), String>,
{
    let mut buf = [0u8; 32];
    fill(&mut buf).map_err(CircleError::EntropyFailure)?;
    if buf.iter().all(|&b| b == 0) {
        return Err(CircleError::EntropyFailure(
            "OS CSPRNG returned all-zero entropy".to_string(),
        ));
    }
    Ok(buf)
}

/// Strictly validate a circle identifier slug (`a-z`, `0-9`, `-`, 1..=32 chars, non-reserved).
pub fn validate_circle_slug(raw: &str) -> Result<String, &'static str> {
    if raw.is_empty() || raw.len() > MAX_CIRCLE_SLUG_LEN {
        return Err("circle_id must be 1..=32 ASCII slug characters");
    }
    if raw.starts_with('-') || raw.ends_with('-') || raw.contains("--") {
        return Err("circle_id cannot start/end with '-' or contain '--'");
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("circle_id must contain only lowercase ASCII letters, digits, or '-'");
    }
    if RESERVED_CIRCLE_SLUGS.contains(&raw) {
        return Err("circle_id is a reserved DNS/system name");
    }
    Ok(raw.to_string())
}

/// Format the MagicDNS suffix for a circle (`<slug>.flx`).
pub fn circle_dns_suffix(circle_id: &str) -> String {
    format!("{circle_id}.{MAGIC_DNS_TLD}")
}

/// Format the CIDR notation for a circle subnet slot (`100.64.<slot>.0/24`).
pub fn circle_subnet_cidr(slot: u8) -> String {
    format!("100.64.{slot}.0/24")
}

/// Format the local gateway IP inside a circle subnet (`100.64.<slot>.1`).
pub const fn circle_gateway_ip(slot: u8) -> Ipv4Addr {
    Ipv4Addr::new(100, 64, slot, 1)
}

/// Deterministically allocate a non-overlapping `100.64.<slot>.0/24` subnet slot for `circle_id`.
pub fn allocate_circle_subnet_slot(circle_id: &str, used_slots: &BTreeSet<u8>) -> Option<u8> {
    if circle_id == super::PERSONAL_CIRCLE_ID && !used_slots.contains(&PERSONAL_CIRCLE_SLOT) {
        return Some(PERSONAL_CIRCLE_SLOT);
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"flx-circle-subnet-slot-v1:");
    hasher.update(circle_id.as_bytes());
    let digest = hasher.finalize();
    let span = u16::from(MAX_CIRCLE_SUBNET_SLOT - MIN_CIRCLE_SUBNET_SLOT);
    // Start in 2..=254 for non-personal circles so slot 1 remains stable for `personal`.
    let base_offset = u16::from_le_bytes([digest.as_bytes()[0], digest.as_bytes()[1]]) % span;
    for step in 0..=span {
        let candidate_num = 2u16 + ((base_offset + step) % span);
        let slot = candidate_num as u8;
        if (MIN_CIRCLE_SUBNET_SLOT..=MAX_CIRCLE_SUBNET_SLOT).contains(&slot)
            && !used_slots.contains(&slot)
        {
            return Some(slot);
        }
    }
    if !used_slots.contains(&PERSONAL_CIRCLE_SLOT) {
        return Some(PERSONAL_CIRCLE_SLOT);
    }
    None
}

/// Deterministically derive a non-colliding host IP `100.64.<slot>.<host>` (`host in 2..=254`).
pub fn derive_circle_peer_ip(
    circle_id: &str,
    slot: u8,
    peer_id: &str,
    used_ips: &BTreeSet<Ipv4Addr>,
) -> Option<Ipv4Addr> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"flx-circle-peer-ip-v1:");
    hasher.update(circle_id.as_bytes());
    hasher.update(&[0u8]);
    hasher.update(peer_id.as_bytes());
    let digest = hasher.finalize();
    let start = (digest.as_bytes()[0] % 253) + 2; // 2..=254
    for offset in 0u16..253 {
        let host = (2 + ((u16::from(start - 2) + offset) % 253)) as u8;
        let ip = Ipv4Addr::new(100, 64, slot, host);
        if is_valid_cgnat_host_ip(ip) && !used_ips.contains(&ip) {
            return Some(ip);
        }
    }
    None
}

/// Build `<device-slug>.<circle-slug>.flx` after strict RFC 1035 label normalization.
pub fn build_circle_peer_fqdn(
    device_name: &str,
    circle_id: &str,
) -> Result<(String, String), String> {
    let slug = normalize_device_slug(device_name).map_err(|e| e.to_string())?;
    let fqdn = format!("{slug}.{circle_id}.{MAGIC_DNS_TLD}");
    Ok((slug, fqdn))
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
