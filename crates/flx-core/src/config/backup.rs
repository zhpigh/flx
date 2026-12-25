//! Encrypted local backup & migration codec (`.flxbackup`).
//!
//! Wire format (`FLXBAK01`):
//! - `[0..8]`   Magic header: `b"FLXBAK01"`
//! - `[8..12]`  PBKDF2-HMAC-SHA256 iterations (u32 big-endian, >= 10_000)
//! - `[12..28]` Salt (16 bytes CSPRNG)
//! - `[28..40]` ChaCha20-Poly1305 Nonce (12 bytes CSPRNG)
//! - `[40..]`   ChaCha20-Poly1305 ciphertext + 16-byte tag with AAD = header `[0..40]`
//!
//! Uses only existing permissive workspace crypto crates (`ring`, `getrandom`, `zeroize`).

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::Path;

use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::config::open_access::OpenAccessConfig;
use crate::config::persistence::{
    MAX_STATE_FILE_BYTES, read_regular_file_nofollow_bounded, write_atomic_file_no_backup,
};
use crate::config::sub_opts::SubFetchVia;
use crate::config::subscription::{SubscriptionMeta, SubscriptionUserinfo};
use crate::config::{ConfigError, Profile, sanitize_profile};
use crate::routing::{NodePolicy, RuleSetsStore, UserRouteRule};

pub const FLX_BACKUP_MAGIC: &[u8; 8] = b"FLXBAK01";
pub const FLX_BACKUP_SCHEMA_VERSION: u32 = 1;
pub const FLX_BACKUP_HEADER_LEN: usize = 8 + 4 + 16 + 12;
pub const DEFAULT_BACKUP_KDF_ITERATIONS: u32 = 100_000;
pub const MIN_BACKUP_KDF_ITERATIONS: u32 = 10_000;
pub const MAX_BACKUP_KDF_ITERATIONS: u32 = 2_000_000;

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("passphrase must not be empty")]
    EmptyPassphrase,
    #[error("invalid backup header or unsupported magic")]
    InvalidFormat,
    #[error("authentication failed (wrong passphrase or tampered backup)")]
    AuthenticationFailed,
    #[error("backup JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("backup I/O error: {0}")]
    Io(#[from] ConfigError),
    #[error("cryptographic failure: {0}")]
    Crypto(&'static str),
}

/// Serializable subscription record preserved inside encrypted `.flxbackup` bundles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupSubscriptionRecord {
    pub group: String,
    pub fetch_url: String,
    pub node_count: usize,
    pub upload_bytes: Option<u64>,
    pub download_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub expire_unix_secs: Option<u64>,
    pub last_updated_unix_secs: u64,
    pub auto_refresh_secs: u64,
    #[serde(default)]
    pub fetch_via: SubFetchVia,
    #[serde(default = "default_ua")]
    pub user_agent: String,
    #[serde(default)]
    pub sync_error: Option<String>,
}

fn default_ua() -> String {
    "flx".to_string()
}

impl BackupSubscriptionRecord {
    pub fn from_meta(meta: &SubscriptionMeta) -> Self {
        Self {
            group: meta.group.clone(),
            fetch_url: meta.fetch_url().to_string(),
            node_count: meta.node_count,
            upload_bytes: meta.upload_bytes,
            download_bytes: meta.download_bytes,
            total_bytes: meta.total_bytes,
            expire_unix_secs: meta.expire_unix_secs,
            last_updated_unix_secs: meta.last_updated_unix_secs,
            auto_refresh_secs: meta.auto_refresh_secs,
            fetch_via: meta.fetch_via,
            user_agent: meta.user_agent.clone(),
            sync_error: meta.sync_error.clone(),
        }
    }

    pub fn to_meta(&self) -> Result<SubscriptionMeta, crate::safety::GuardrailError> {
        let userinfo = SubscriptionUserinfo {
            upload_bytes: self.upload_bytes,
            download_bytes: self.download_bytes,
            total_bytes: self.total_bytes,
            expire_unix_secs: self.expire_unix_secs,
        };
        let has_any = userinfo.upload_bytes.is_some()
            || userinfo.download_bytes.is_some()
            || userinfo.total_bytes.is_some()
            || userinfo.expire_unix_secs.is_some();
        SubscriptionMeta::new(
            &self.group,
            &self.fetch_url,
            self.node_count,
            has_any.then_some(userinfo),
            self.last_updated_unix_secs,
            self.auto_refresh_secs,
        )
        .and_then(|m| {
            m.with_fetch_options(self.fetch_via, &self.user_agent, self.sync_error.as_deref())
        })
    }
}

/// Persisted circle metadata captured in `.flxbackup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupCircleRecord {
    pub circle_id: String,
    pub display_name: String,
    pub enabled: bool,
}

/// Mesh identity & self-device settings captured in `.flxbackup`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupMeshMetadata {
    pub local_node_id: String,
    pub local_pubkey_fingerprint: String,
    pub self_device_name: String,
    #[serde(default)]
    pub shields_up: bool,
    #[serde(default)]
    pub allow_exit_node: bool,
    #[serde(default)]
    pub share_local_subnet: bool,
    #[serde(default)]
    pub subnet_cidrs: Vec<String>,
    #[serde(default)]
    pub custom_relay_url: Option<String>,
}

/// Full versioned plaintext bundle sealed inside an authenticated `.flxbackup` archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupBundle {
    pub schema_version: u32,
    pub created_at_unix: u64,
    pub profile: Profile,
    #[serde(default)]
    pub user_rules: Vec<UserRouteRule>,
    #[serde(default)]
    pub node_policies: BTreeMap<String, NodePolicy>,
    #[serde(default)]
    pub subscriptions: Vec<BackupSubscriptionRecord>,
    #[serde(default)]
    pub rulesets: RuleSetsStore,
    #[serde(default)]
    pub circles: Vec<BackupCircleRecord>,
    #[serde(default)]
    pub mesh_identity: BackupMeshMetadata,
    #[serde(default)]
    pub open_access: OpenAccessConfig,
    #[serde(default)]
    pub preferences: Value,
}

impl Default for BackupBundle {
    fn default() -> Self {
        Self {
            schema_version: FLX_BACKUP_SCHEMA_VERSION,
            created_at_unix: 0,
            profile: Profile::default(),
            user_rules: Vec::new(),
            node_policies: BTreeMap::new(),
            subscriptions: Vec::new(),
            rulesets: RuleSetsStore::default(),
            circles: Vec::new(),
            mesh_identity: BackupMeshMetadata::default(),
            open_access: OpenAccessConfig::default(),
            preferences: Value::Object(serde_json::Map::new()),
        }
    }
}

fn derive_backup_key(
    passphrase: &str,
    salt: &[u8; 16],
    iterations: u32,
) -> Result<Zeroizing<[u8; 32]>, BackupError> {
    if passphrase.is_empty() {
        return Err(BackupError::EmptyPassphrase);
    }
    let iter = NonZeroU32::new(iterations).ok_or(BackupError::InvalidFormat)?;
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iter,
        salt,
        passphrase.as_bytes(),
        &mut *key,
    );
    Ok(key)
}

/// Encrypt and authenticate `bundle` into the versioned `FLXBAK01` binary format.
pub fn seal_flx_backup(bundle: &BackupBundle, passphrase: &str) -> Result<Vec<u8>, BackupError> {
    seal_flx_backup_with_iterations(bundle, passphrase, DEFAULT_BACKUP_KDF_ITERATIONS)
}

pub fn seal_flx_backup_with_iterations(
    bundle: &BackupBundle,
    passphrase: &str,
    iterations: u32,
) -> Result<Vec<u8>, BackupError> {
    if !(MIN_BACKUP_KDF_ITERATIONS..=MAX_BACKUP_KDF_ITERATIONS).contains(&iterations) {
        return Err(BackupError::InvalidFormat);
    }
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    getrandom::fill(&mut salt).map_err(|_| BackupError::Crypto("csprng salt failed"))?;
    getrandom::fill(&mut nonce_bytes).map_err(|_| BackupError::Crypto("csprng nonce failed"))?;

    let key_bytes = derive_backup_key(passphrase, &salt, iterations)?;
    let unbound = UnboundKey::new(&aead::CHACHA20_POLY1305, &*key_bytes)
        .map_err(|_| BackupError::Crypto("aead key init failed"))?;
    let sealing_key = LessSafeKey::new(unbound);

    let mut header = Vec::with_capacity(FLX_BACKUP_HEADER_LEN);
    header.extend_from_slice(FLX_BACKUP_MAGIC);
    header.extend_from_slice(&iterations.to_be_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&nonce_bytes);

    let mut in_out = crate::to_compact_json_vec(bundle)?;
    sealing_key
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(&header),
            &mut in_out,
        )
        .map_err(|_| BackupError::Crypto("aead seal failed"))?;

    let mut out = Vec::with_capacity(header.len() + in_out.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&in_out);
    Ok(out)
}

/// Decrypt, verify AAD + AEAD tag, and strictly deserialize a `FLXBAK01` backup archive.
pub fn open_flx_backup(raw: &[u8], passphrase: &str) -> Result<BackupBundle, BackupError> {
    if passphrase.is_empty() {
        return Err(BackupError::EmptyPassphrase);
    }
    if raw.len() < FLX_BACKUP_HEADER_LEN + aead::CHACHA20_POLY1305.tag_len()
        || (raw.len() as u64) > MAX_STATE_FILE_BYTES
    {
        return Err(BackupError::InvalidFormat);
    }
    if &raw[0..8] != FLX_BACKUP_MAGIC {
        return Err(BackupError::InvalidFormat);
    }
    let iterations = u32::from_be_bytes([raw[8], raw[9], raw[10], raw[11]]);
    if !(MIN_BACKUP_KDF_ITERATIONS..=MAX_BACKUP_KDF_ITERATIONS).contains(&iterations) {
        return Err(BackupError::InvalidFormat);
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&raw[12..28]);
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes.copy_from_slice(&raw[28..40]);

    let key_bytes = derive_backup_key(passphrase, &salt, iterations)?;
    let unbound = UnboundKey::new(&aead::CHACHA20_POLY1305, &*key_bytes)
        .map_err(|_| BackupError::Crypto("aead key init failed"))?;
    let opening_key = LessSafeKey::new(unbound);

    let mut buf = raw[FLX_BACKUP_HEADER_LEN..].to_vec();
    let plaintext = opening_key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(&raw[..FLX_BACKUP_HEADER_LEN]),
            &mut buf,
        )
        .map_err(|_| BackupError::AuthenticationFailed)?;

    let mut bundle: BackupBundle =
        crate::config::backup_parse::parse_backup_bundle_bytes(plaintext)?;
    if bundle.schema_version != FLX_BACKUP_SCHEMA_VERSION {
        return Err(BackupError::InvalidFormat);
    }
    let _ = sanitize_profile(&mut bundle.profile);
    Ok(bundle)
}

/// Seal and atomically write an encrypted `.flxbackup` file (`0600`, anti-symlink).
pub fn export_flx_backup_file(
    path: &Path,
    bundle: &BackupBundle,
    passphrase: &str,
) -> Result<usize, BackupError> {
    let bytes = seal_flx_backup(bundle, passphrase)?;
    write_atomic_file_no_backup(path, &bytes)?;
    Ok(bytes.len())
}

/// Read (no-follow, bounded) and decrypt an encrypted `.flxbackup` file.
pub fn import_flx_backup_file(path: &Path, passphrase: &str) -> Result<BackupBundle, BackupError> {
    let raw = read_regular_file_nofollow_bounded(path, MAX_STATE_FILE_BYTES)?;
    open_flx_backup(&raw, passphrase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{OutboundNode, OutboundProtocol, RoutingMode};

    #[test]
    fn backup_roundtrip_wrong_passphrase_and_tamper_rejection() {
        let mut bundle = BackupBundle {
            created_at_unix: 1_766_000_000,
            ..Default::default()
        };
        bundle.profile.mode = RoutingMode::Global;
        bundle.profile.nodes.push(OutboundNode::new(
            "hk-01",
            OutboundProtocol::Vless,
            "198.51.100.10",
            443,
            Some("secret-uuid".into()),
            BTreeMap::new(),
        ));
        bundle.mesh_identity.shields_up = true;
        bundle.open_access.http_enabled = true;
        bundle.open_access.http_port = 7891;

        let sealed = seal_flx_backup_with_iterations(&bundle, "correct-horse-battery", 10_000)
            .expect("seal backup");
        assert_eq!(&sealed[0..8], FLX_BACKUP_MAGIC);

        let opened = open_flx_backup(&sealed, "correct-horse-battery").expect("open backup");
        assert_eq!(opened.profile.mode, RoutingMode::Global);
        assert!(opened.mesh_identity.shields_up);
        assert_eq!(opened.open_access.http_port, 7891);
        assert!(opened.profile.nodes.iter().any(|n| n.name == "hk-01"));

        // Wrong passphrase must fail authentication.
        let wrong = open_flx_backup(&sealed, "wrong-passphrase");
        assert!(matches!(wrong, Err(BackupError::AuthenticationFailed)));

        // Tampering with ciphertext must fail authentication.
        let mut tampered_ct = sealed.clone();
        let last = tampered_ct.len() - 1;
        tampered_ct[last] ^= 0x01;
        assert!(matches!(
            open_flx_backup(&tampered_ct, "correct-horse-battery"),
            Err(BackupError::AuthenticationFailed)
        ));

        // Tampering with header salt/nonce (AAD) must fail authentication.
        let mut tampered_hdr = sealed.clone();
        tampered_hdr[15] ^= 0x80;
        assert!(matches!(
            open_flx_backup(&tampered_hdr, "correct-horse-battery"),
            Err(BackupError::AuthenticationFailed)
        ));
    }
}
