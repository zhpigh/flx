//! RSI #09 `0600` `O_NOFOLLOW` `.bak` atomic persistence for sovereign device pairing state.

use std::net::IpAddr;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flx_core::config::{
    ConfigError, LoadRecoveryMeta, backup_path_for, is_permission_refusal, path_exists_nofollow,
    read_regular_file_nofollow, sanitize_control_text, write_atomic_restricted_file_checked,
};
use serde::{Deserialize, Serialize};

use crate::identity::{compute_pubkey_fingerprint, decode_hex, encode_hex};
use crate::pairing::validate_relay_url;
use crate::sovereign::types::{
    MAX_PENDING_PAIR_REQUESTS, MAX_TRUSTED_PEERS, PeerLifecycleState, PendingPairRecord,
    PermanentPairingSecret, TrustedPeerRecord,
};

#[derive(Debug, Serialize)]
struct PersistedSovereignOut<'a> {
    version: u32,
    device_seed_b64: String,
    pair_token_b64: String,
    pair_epoch: u64,
    created_at_unix: u64,
    relay_url: &'a str,
    next_req_seq: u64,
    pending: &'a [PendingPairRecord],
    trusted: &'a [TrustedPeerRecord],
}

#[derive(Debug, Deserialize)]
struct UntrustedSovereignFile {
    version: u32,
    device_seed_b64: String,
    pair_token_b64: String,
    #[serde(default = "default_epoch")]
    pair_epoch: u64,
    #[serde(default)]
    created_at_unix: u64,
    relay_url: String,
    #[serde(default)]
    next_req_seq: u64,
    #[serde(default)]
    pending: Vec<UntrustedPendingRec>,
    #[serde(default)]
    trusted: Vec<UntrustedTrustedRec>,
}

const fn default_epoch() -> u64 {
    1
}

#[derive(Debug, Deserialize)]
struct UntrustedPendingRec {
    request_id: String,
    #[allow(dead_code)]
    peer_id: String,
    pubkey_hex: String,
    device_name: String,
    presented_code_kind: String,
    pair_epoch: u64,
    requested_at_unix: u64,
}

#[derive(Debug, Deserialize)]
struct UntrustedTrustedRec {
    peer_id: String,
    pubkey_hex: String,
    device_name: String,
    virtual_ip: IpAddr,
    #[serde(default)]
    is_own_device: bool,
    lifecycle_state: PeerLifecycleState,
    #[serde(default)]
    trusted_at_unix: u64,
    #[serde(default)]
    last_connected_unix: Option<u64>,
    #[serde(default)]
    last_disconnected_unix: Option<u64>,
}

pub(crate) struct LoadedSovereignData {
    pub secret: PermanentPairingSecret,
    pub next_req_seq: u64,
    pub pending: Vec<PendingPairRecord>,
    pub trusted: Vec<TrustedPeerRecord>,
}

fn is_valid_sovereign_bytes(raw: &[u8]) -> bool {
    parse_sovereign_bytes(raw).is_ok()
}

pub(crate) fn save_sovereign_state_atomic(
    path: &Path,
    secret: &PermanentPairingSecret,
    next_req_seq: u64,
    pending: &[PendingPairRecord],
    trusted: &[TrustedPeerRecord],
) -> Result<(), ConfigError> {
    let body = serde_json::to_string_pretty(&PersistedSovereignOut {
        version: 1,
        device_seed_b64: URL_SAFE_NO_PAD.encode(secret.device_seed),
        pair_token_b64: URL_SAFE_NO_PAD.encode(secret.pair_token),
        pair_epoch: secret.pair_epoch,
        created_at_unix: secret.created_at_unix,
        relay_url: &secret.relay_url,
        next_req_seq,
        pending,
        trusted,
    })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_sovereign_bytes)
}

pub(crate) fn load_sovereign_state_with_recovery(
    path: &Path,
) -> Result<(Option<LoadedSovereignData>, LoadRecoveryMeta), ConfigError> {
    let bak = backup_path_for(path);
    if !path_exists_nofollow(path) {
        if path_exists_nofollow(&bak) {
            let raw = read_regular_file_nofollow(&bak)?;
            let (data, sanitized_fields) = parse_sovereign_bytes(&raw)?;
            return Ok((
                Some(data),
                LoadRecoveryMeta {
                    recovered_from_backup: true,
                    primary_error: Some("primary sovereign mesh state missing".to_string()),
                    sanitized_fields,
                },
            ));
        }
        return Ok((None, LoadRecoveryMeta::default()));
    }
    match read_regular_file_nofollow(path).and_then(|raw| parse_sovereign_bytes(&raw)) {
        Ok((data, sanitized_fields)) => Ok((
            Some(data),
            LoadRecoveryMeta {
                recovered_from_backup: false,
                primary_error: None,
                sanitized_fields,
            },
        )),
        Err(primary_err) => {
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
                && let Ok(raw) = read_regular_file_nofollow(&bak)
                && let Ok((data, sanitized_fields)) = parse_sovereign_bytes(&raw)
            {
                return Ok((
                    Some(data),
                    LoadRecoveryMeta {
                        recovered_from_backup: true,
                        primary_error: Some(primary_err.to_string()),
                        sanitized_fields,
                    },
                ));
            }
            Err(primary_err)
        }
    }
}

fn parse_sovereign_bytes(raw: &[u8]) -> Result<(LoadedSovereignData, usize), ConfigError> {
    let dto: UntrustedSovereignFile = flx_core::parse_json_utf8(raw)?;
    if dto.version != 1 {
        return Err(ConfigError::ParseError(format!(
            "unsupported sovereign mesh state version {}",
            dto.version
        )));
    }
    validate_relay_url(&dto.relay_url)
        .map_err(|_| ConfigError::ParseError("invalid persisted relay_url".to_string()))?;
    let seed_vec = URL_SAFE_NO_PAD
        .decode(dto.device_seed_b64.as_bytes())
        .map_err(|_| ConfigError::ParseError("invalid device_seed_b64".to_string()))?;
    let tok_vec = URL_SAFE_NO_PAD
        .decode(dto.pair_token_b64.as_bytes())
        .map_err(|_| ConfigError::ParseError("invalid pair_token_b64".to_string()))?;
    let device_seed: [u8; 32] = seed_vec
        .try_into()
        .map_err(|_| ConfigError::ParseError("device_seed must be 32 bytes".to_string()))?;
    let pair_token: [u8; 32] = tok_vec
        .try_into()
        .map_err(|_| ConfigError::ParseError("pair_token must be 32 bytes".to_string()))?;

    let mut sanitized = 0usize;
    let mut pending = Vec::new();
    for p in dto.pending.into_iter().take(MAX_PENDING_PAIR_REQUESTS) {
        let Some(pub_bytes) = decode_hex(&p.pubkey_hex).filter(|b| b.len() == 32) else {
            sanitized += 1;
            continue;
        };
        let (rid, c1) = sanitize_control_text(&p.request_id);
        let (name, c2) = sanitize_control_text(&p.device_name);
        if c1 || c2 || rid.is_empty() {
            sanitized += 1;
            if rid.is_empty() {
                continue;
            }
        }
        let pubkey_hex = encode_hex(&pub_bytes);
        pending.push(PendingPairRecord {
            request_id: rid,
            peer_id: format!("flx://peer/{pubkey_hex}"),
            pubkey_hex,
            pubkey_fingerprint: compute_pubkey_fingerprint(&pub_bytes),
            device_name: if name.is_empty() {
                "device".to_string()
            } else {
                name
            },
            presented_code_kind: p.presented_code_kind,
            pair_epoch: p.pair_epoch,
            requested_at_unix: p.requested_at_unix,
        });
    }

    let mut trusted = Vec::new();
    for t in dto.trusted.into_iter().take(MAX_TRUSTED_PEERS) {
        let Some(pub_bytes) = decode_hex(&t.pubkey_hex).filter(|b| b.len() == 32) else {
            sanitized += 1;
            continue;
        };
        if t.lifecycle_state == PeerLifecycleState::PendingApproval {
            sanitized += 1;
            continue;
        }
        let (name, c1) = sanitize_control_text(&t.device_name);
        if c1 {
            sanitized += 1;
        }
        let pubkey_hex = encode_hex(&pub_bytes);
        let peer_id = format!("flx://peer/{pubkey_hex}");
        if peer_id != t.peer_id {
            sanitized += 1;
        }
        trusted.push(TrustedPeerRecord {
            peer_id,
            pubkey_hex,
            pubkey_fingerprint: compute_pubkey_fingerprint(&pub_bytes),
            device_name: if name.is_empty() {
                "device".to_string()
            } else {
                name
            },
            virtual_ip: t.virtual_ip,
            is_own_device: t.is_own_device,
            lifecycle_state: t.lifecycle_state,
            egress_allowed: t.lifecycle_state == PeerLifecycleState::Connected,
            trusted_at_unix: t.trusted_at_unix,
            last_connected_unix: t.last_connected_unix,
            last_disconnected_unix: t.last_disconnected_unix,
        });
    }

    Ok((
        LoadedSovereignData {
            secret: PermanentPairingSecret {
                device_seed,
                pair_token,
                pair_epoch: dto.pair_epoch.max(1),
                created_at_unix: dto.created_at_unix,
                relay_url: dto.relay_url,
            },
            next_req_seq: dto.next_req_seq,
            pending,
            trusted,
        },
        sanitized,
    ))
}
