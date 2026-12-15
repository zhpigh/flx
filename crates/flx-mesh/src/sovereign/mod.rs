//! Wave 18A permanent one-device-one-code pairing, first-time human approval queue,
//! and 3-state sovereign mesh peer lifecycle (`PendingApproval` -> `Connected` <-> `Disconnected` / `forget`).

pub mod codec;
mod lifecycle;
pub mod persist;
pub mod types;

use std::collections::BTreeMap;
use std::io::Error;
use std::path::{Path, PathBuf};

use flx_core::GuardrailError;
use flx_core::config::{ConfigError, LoadRecoveryMeta, sanitize_control_text};

use crate::identity::{PeerIdentity, compute_pubkey_fingerprint, decode_hex, encode_hex};
use crate::pairing::{derive_pair_fingerprint, derive_relay_credentials, validate_relay_url};
pub use codec::{
    derive_short_code, format_permanent_uri, normalize_short_code, parse_permanent_code,
};
use persist::{load_sovereign_state_with_recovery, save_sovereign_state_atomic};
pub use types::{
    MAX_PENDING_PAIR_REQUESTS, MAX_TRUSTED_PEERS, ParsedPermanentCode, PeerLifecycleState,
    PendingPairRequestView, PermanentPairingView, TrustedPeerView,
};
use types::{PendingPairRecord, PermanentPairingSecret, TrustedPeerRecord};

const DEFAULT_FALLBACK_RELAY: &str = "https://relay-us.flx.network:443";

/// Sovereign device permanent pairing credential + first-time approval + trusted peers manager.
#[derive(Debug)]
pub struct SovereignPairManager {
    pub(crate) secret: PermanentPairingSecret,
    pub(crate) next_req_seq: u64,
    pub(crate) pending: Vec<PendingPairRecord>,
    pub(crate) trusted: BTreeMap<String, TrustedPeerRecord>,
    pub(crate) state_path: Option<PathBuf>,
}

impl SovereignPairManager {
    /// Generate a fresh sovereign device identity seed and permanent pairing credential.
    pub fn generate(relay_url: String, now_unix: u64) -> Result<(Self, PeerIdentity), Error> {
        let mut device_seed = [0u8; 32];
        getrandom::fill(&mut device_seed).map_err(|_| Error::other("OS CSPRNG seed failure"))?;
        Self::from_seed(device_seed, relay_url, now_unix)
    }

    /// Construct from an explicit 32-byte seed (deterministic for tests).
    pub fn from_seed(
        device_seed: [u8; 32],
        relay_url: String,
        now_unix: u64,
    ) -> Result<(Self, PeerIdentity), Error> {
        let mut pair_token = [0u8; 32];
        getrandom::fill(&mut pair_token).map_err(|_| Error::other("OS CSPRNG token failure"))?;
        let identity = PeerIdentity::from_seed(&device_seed)?;
        let safe_relay = if validate_relay_url(&relay_url).is_ok() {
            relay_url
        } else {
            DEFAULT_FALLBACK_RELAY.to_string()
        };
        Ok((
            Self {
                secret: PermanentPairingSecret {
                    device_seed,
                    pair_token,
                    pair_epoch: 1,
                    created_at_unix: now_unix,
                    relay_url: safe_relay,
                },
                next_req_seq: 0,
                pending: Vec::new(),
                trusted: BTreeMap::new(),
                state_path: None,
            },
            identity,
        ))
    }

    /// Load persisted state (`0600` `O_NOFOLLOW` `.bak`) or persist newly initialized state on first boot.
    pub fn load_or_init(
        path: &Path,
        default_relay: String,
        now_unix: u64,
    ) -> Result<(Self, PeerIdentity, LoadRecoveryMeta), ConfigError> {
        let (loaded, meta) = load_sovereign_state_with_recovery(path)?;
        if let Some(data) = loaded {
            let identity = PeerIdentity::from_seed(&data.secret.device_seed)?;
            let mut trusted = BTreeMap::new();
            for rec in data.trusted {
                trusted.insert(rec.peer_id.clone(), rec);
            }
            return Ok((
                Self {
                    secret: data.secret,
                    next_req_seq: data.next_req_seq,
                    pending: data.pending,
                    trusted,
                    state_path: Some(path.to_path_buf()),
                },
                identity,
                meta,
            ));
        }
        let (mut mgr, identity) = Self::generate(default_relay, now_unix)?;
        mgr.state_path = Some(path.to_path_buf());
        mgr.persist_if_configured()?;
        Ok((mgr, identity, meta))
    }

    pub fn set_state_path(&mut self, path: PathBuf) -> Result<(), ConfigError> {
        self.state_path = Some(path);
        self.persist_if_configured()
    }

    /// Derive a domain-separated 32-byte key for sealing owner-approved subscription sync bundles.
    pub fn derive_sub_share_seal_key(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(b"flx-sovereign-sub-share-seal-v1:");
        h.update(&self.secret.device_seed);
        *h.finalize().as_bytes()
    }

    /// Export all 3 equivalent permanent pairing forms (`pair_link`, `qr_payload`, `short_code`).
    pub fn export_permanent_view(
        &self,
        identity: &PeerIdentity,
        relay_override: Option<&str>,
    ) -> Result<PermanentPairingView, GuardrailError> {
        let relay_url = match relay_override {
            Some(r) if !r.trim().is_empty() => {
                validate_relay_url(r)
                    .map_err(|e| GuardrailError::invalid_argument("relay_url", &e.to_string()))?;
                r.to_string()
            }
            _ => self.secret.relay_url.clone(),
        };
        let short_code = derive_short_code(identity.pubkey_bytes(), &self.secret.pair_token);
        let pair_link = format_permanent_uri(
            "flx://pair",
            &relay_url,
            &self.secret.pair_token,
            identity.pubkey_hex(),
            &short_code,
        );
        let qr_payload = format_permanent_uri(
            "flx://pair/qr",
            &relay_url,
            &self.secret.pair_token,
            identity.pubkey_hex(),
            &short_code,
        );
        let tok_fp = derive_pair_fingerprint(&self.secret.pair_token);
        let (_, _, routing_tag) = derive_relay_credentials(&self.secret.pair_token);
        Ok(PermanentPairingView {
            device_node_id: identity.node_id().to_string(),
            pubkey_hex: identity.pubkey_hex().to_string(),
            pubkey_fingerprint: identity.pubkey_fingerprint().to_string(),
            relay_url,
            uri: pair_link.clone(),
            pair_link,
            qr_payload,
            short_code,
            token_fingerprint_sha256: encode_hex(&tok_fp),
            routing_tag: encode_hex(&routing_tag),
            pair_epoch: self.secret.pair_epoch,
            never_expires: true,
            expires_at: 0,
            ttl_secs: 0,
            zero_audit_plaintext: true,
            auth_domain_separated: true,
        })
    }

    /// Rotate permanent pairing credential (invalidates old codes; NEVER affects trusted peers).
    pub fn regenerate(
        &mut self,
        identity: &PeerIdentity,
        relay_override: Option<&str>,
        now_unix: u64,
    ) -> Result<PermanentPairingView, GuardrailError> {
        let next_relay = match relay_override {
            Some(r) if !r.trim().is_empty() => {
                validate_relay_url(r)
                    .map_err(|e| GuardrailError::invalid_argument("relay_url", &e.to_string()))?;
                r.to_string()
            }
            _ => self.secret.relay_url.clone(),
        };
        let mut next_token = [0u8; 32];
        getrandom::fill(&mut next_token)
            .map_err(|_| GuardrailError::invalid_argument("rng", "OS CSPRNG failure"))?;
        let old_secret = self.secret.clone();
        let old_pending = self.pending.clone();
        self.secret.pair_token = next_token;
        self.secret.pair_epoch = self.secret.pair_epoch.saturating_add(1);
        self.secret.created_at_unix = now_unix;
        self.secret.relay_url = next_relay;
        self.pending.clear();
        if let Err(err) = self.persist_if_configured() {
            self.secret = old_secret;
            self.pending = old_pending;
            return Err(GuardrailError::invalid_argument(
                "persist",
                &err.to_string(),
            ));
        }
        self.export_permanent_view(identity, None)
    }

    /// Constant-time verify a presented permanent code (`pair_link`, `qr_payload`, or `short_code`).
    pub fn verify_presented_code(
        &self,
        identity: &PeerIdentity,
        presented: &str,
    ) -> Result<&'static str, GuardrailError> {
        let parsed = parse_permanent_code(presented)
            .map_err(|e| GuardrailError::invalid_argument("code", &e.to_string()))?;
        let expected_short = derive_short_code(identity.pubkey_bytes(), &self.secret.pair_token);
        match parsed {
            ParsedPermanentCode::ShortCode(code) => {
                if ct_eq(code.as_bytes(), expected_short.as_bytes()) {
                    Ok("short_code")
                } else {
                    Err(GuardrailError::unauthorized(
                        "pair.request",
                        "pairing short code is invalid or has been regenerated",
                    ))
                }
            }
            ParsedPermanentCode::Uri {
                kind,
                pubkey_hex,
                raw_token,
                short_code,
                ..
            } => {
                let pub_ok = ct_eq(pubkey_hex.as_bytes(), identity.pubkey_hex().as_bytes());
                let tok_ok = ct_eq(&raw_token, &self.secret.pair_token);
                let code_ok = short_code
                    .as_deref()
                    .is_none_or(|c| ct_eq(c.as_bytes(), expected_short.as_bytes()));
                if pub_ok && tok_ok && code_ok {
                    Ok(kind)
                } else {
                    Err(GuardrailError::unauthorized(
                        "pair.request",
                        "pairing credential is invalid or has been regenerated",
                    ))
                }
            }
        }
    }

    /// Submit a first-time pairing request using the device's permanent code -> `PendingApproval`.
    pub fn submit_pair_request(
        &mut self,
        identity: &PeerIdentity,
        presented_code: &str,
        peer_pubkey_hex: &str,
        device_name: &str,
        now_unix: u64,
    ) -> Result<PendingPairRequestView, GuardrailError> {
        let code_kind = self.verify_presented_code(identity, presented_code)?;
        let pub_bytes = decode_hex(peer_pubkey_hex.trim())
            .filter(|b| b.len() == 32)
            .ok_or_else(|| {
                GuardrailError::invalid_argument(
                    "peer_pubkey_hex",
                    "peer_pubkey_hex must be 64 hex chars (32-byte Ed25519 pubkey)",
                )
            })?;
        let clean_pub = encode_hex(&pub_bytes);
        if clean_pub == identity.pubkey_hex() {
            return Err(GuardrailError::invalid_argument(
                "peer_pubkey_hex",
                "cannot pair device with itself",
            ));
        }
        let peer_id = format!("flx://peer/{clean_pub}");
        if self.trusted.contains_key(&peer_id) {
            return Err(GuardrailError::conflict(
                "device is already trusted; use mesh.reconnect instead",
            ));
        }
        if let Some(existing) = self.pending.iter().find(|r| r.peer_id == peer_id) {
            return Ok(existing.to_view());
        }
        let (clean_name, _) = sanitize_control_text(device_name);
        let final_name = if clean_name.is_empty() {
            "unnamed-device".to_string()
        } else {
            clean_name.chars().take(64).collect()
        };
        if self.pending.len() >= MAX_PENDING_PAIR_REQUESTS {
            self.pending.remove(0);
        }
        self.next_req_seq = self.next_req_seq.saturating_add(1);
        let rec = PendingPairRecord {
            request_id: format!("pairreq-{}-{now_unix}", self.next_req_seq),
            peer_id,
            pubkey_hex: clean_pub,
            pubkey_fingerprint: compute_pubkey_fingerprint(&pub_bytes),
            device_name: final_name,
            presented_code_kind: code_kind.to_string(),
            pair_epoch: self.secret.pair_epoch,
            requested_at_unix: now_unix,
        };
        let view = rec.to_view();
        self.pending.push(rec);
        self.persist_if_configured()
            .map_err(|e| GuardrailError::invalid_argument("persist", &e.to_string()))?;
        Ok(view)
    }

    pub fn list_pending(&self) -> Vec<PendingPairRequestView> {
        self.pending
            .iter()
            .map(PendingPairRecord::to_view)
            .collect()
    }

    pub fn list_trusted(&self) -> Vec<TrustedPeerView> {
        self.trusted
            .values()
            .map(TrustedPeerRecord::to_view)
            .collect()
    }

    pub fn trusted_peer(&self, peer_id: &str) -> Option<TrustedPeerView> {
        self.trusted.get(peer_id).map(TrustedPeerRecord::to_view)
    }

    pub(crate) fn persist_if_configured(&self) -> Result<(), ConfigError> {
        let Some(ref path) = self.state_path else {
            return Ok(());
        };
        let trusted_vec: Vec<TrustedPeerRecord> = self.trusted.values().cloned().collect();
        save_sovereign_state_atomic(
            path,
            &self.secret,
            self.next_req_seq,
            &self.pending,
            &trusted_vec,
        )
    }
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
