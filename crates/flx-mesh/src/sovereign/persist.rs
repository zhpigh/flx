//! RSI #09 `0600` `O_NOFOLLOW` `.bak` atomic persistence for sovereign device pairing state.

use std::net::IpAddr;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flx_core::config::{
    ConfigError, LoadRecoveryMeta, read_regular_file_nofollow, sanitize_control_text,
    write_atomic_restricted_file_checked,
};
use serde::Serialize;
use serde_json::Value;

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

#[derive(Debug)]
struct UntrustedSovereignFile {
    version: u32,
    device_seed_b64: String,
    pair_token_b64: String,
    pair_epoch: u64,
    created_at_unix: u64,
    relay_url: String,
    next_req_seq: u64,
    pending: Vec<UntrustedPendingRec>,
    trusted: Vec<UntrustedTrustedRec>,
}

#[derive(Debug)]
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

#[derive(Debug)]
struct UntrustedTrustedRec {
    peer_id: String,
    pubkey_hex: String,
    device_name: String,
    virtual_ip: IpAddr,
    is_own_device: bool,
    lifecycle_state: PeerLifecycleState,
    trusted_at_unix: u64,
    last_connected_unix: Option<u64>,
    last_disconnected_unix: Option<u64>,
}

fn parse_sovereign_dto(raw: &[u8]) -> Result<UntrustedSovereignFile, ConfigError> {
    let val: Value = flx_core::parse_json_utf8(raw)?;
    let me = |e: flx_core::GuardrailError| ConfigError::ParseError(e.to_string());
    let obj = flx_core::JsonObj::from_value(&val, false).map_err(me)?;
    let mut pending = Vec::new();
    if let Some(arr) = obj.get("pending").and_then(Value::as_array) {
        for item in arr {
            let o = flx_core::JsonObj::from_value(item, false).map_err(me)?;
            pending.push(UntrustedPendingRec {
                request_id: o.req_str("request_id").map_err(me)?,
                peer_id: o.req_str("peer_id").map_err(me)?,
                pubkey_hex: o.req_str("pubkey_hex").map_err(me)?,
                device_name: o.req_str("device_name").map_err(me)?,
                presented_code_kind: o.req_str("presented_code_kind").map_err(me)?,
                pair_epoch: o.req_u64("pair_epoch").map_err(me)?,
                requested_at_unix: o.req_u64("requested_at_unix").map_err(me)?,
            });
        }
    }
    let mut trusted = Vec::new();
    if let Some(arr) = obj.get("trusted").and_then(Value::as_array) {
        for item in arr {
            let o = flx_core::JsonObj::from_value(item, false).map_err(me)?;
            let ip_s = o.req_str("virtual_ip").map_err(me)?;
            let virtual_ip: IpAddr = ip_s
                .parse()
                .map_err(|_| ConfigError::ParseError("invalid virtual_ip".to_string()))?;
            let st_s = o.req_str("lifecycle_state").map_err(me)?;
            let lifecycle_state = match st_s.as_str() {
                "pending_approval" => PeerLifecycleState::PendingApproval,
                "connected" => PeerLifecycleState::Connected,
                "disconnected" => PeerLifecycleState::Disconnected,
                _ => {
                    return Err(ConfigError::ParseError(
                        "invalid lifecycle_state".to_string(),
                    ));
                }
            };
            trusted.push(UntrustedTrustedRec {
                peer_id: o.req_str("peer_id").map_err(me)?,
                pubkey_hex: o.req_str("pubkey_hex").map_err(me)?,
                device_name: o.req_str("device_name").map_err(me)?,
                virtual_ip,
                is_own_device: o.opt_bool("is_own_device").map_err(me)?.unwrap_or(false),
                lifecycle_state,
                trusted_at_unix: o.opt_u64("trusted_at_unix").map_err(me)?.unwrap_or(0),
                last_connected_unix: o.opt_u64("last_connected_unix").map_err(me)?,
                last_disconnected_unix: o.opt_u64("last_disconnected_unix").map_err(me)?,
            });
        }
    }
    Ok(UntrustedSovereignFile {
        version: obj.req_u32("version").map_err(me)?,
        device_seed_b64: obj.req_str("device_seed_b64").map_err(me)?,
        pair_token_b64: obj.req_str("pair_token_b64").map_err(me)?,
        pair_epoch: obj.opt_u64("pair_epoch").map_err(me)?.unwrap_or(1),
        created_at_unix: obj.opt_u64("created_at_unix").map_err(me)?.unwrap_or(0),
        relay_url: obj.req_str("relay_url").map_err(me)?,
        next_req_seq: obj.opt_u64("next_req_seq").map_err(me)?.unwrap_or(0),
        pending,
        trusted,
    })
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
    let body = flx_core::to_pretty_json_string(&PersistedSovereignOut {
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

fn parse_sovereign_file(path: &Path) -> Result<(Option<LoadedSovereignData>, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let (data, sanitized) = parse_sovereign_bytes(&raw)?;
    Ok((Some(data), sanitized))
}

pub(crate) fn load_sovereign_state_with_recovery(
    path: &Path,
) -> Result<(Option<LoadedSovereignData>, LoadRecoveryMeta), ConfigError> {
    flx_core::config::persistence::load_file_with_bak_recovery(
        path,
        "primary sovereign mesh state missing",
        || None,
        parse_sovereign_file,
    )
}

fn parse_sovereign_bytes(raw: &[u8]) -> Result<(LoadedSovereignData, usize), ConfigError> {
    let dto = parse_sovereign_dto(raw)?;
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
