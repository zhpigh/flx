//! Authenticated bundle encryption and RSI #09 `0600` `.bak` persistence for `SubShareStore`.

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::{
    ConfigError, LoadRecoveryMeta, read_regular_file_nofollow, sanitize_control_text,
    write_atomic_restricted_file_checked,
};
use crate::safety::GuardrailError;
use crate::sub_share::SubShareStore;
use crate::sub_share::types::{
    MAX_SUB_SHARE_GRANTS, MAX_SUB_SHARE_REQUESTS, SubShareGrantRecord, SubShareMode,
    SubShareRequestRecord, SubShareRequestState,
};

#[derive(Debug, Serialize)]
struct PersistedSubShareOut<'a> {
    version: u32,
    next_seq: u64,
    requests: &'a [SubShareRequestRecord],
    grants: &'a [SubShareGrantRecord],
}

#[derive(Debug)]
struct UntrustedSubShareFile {
    #[allow(dead_code)]
    version: u32,
    next_seq: u64,
    requests: Vec<UntrustedRequestRec>,
    grants: Vec<UntrustedGrantRec>,
}

#[derive(Debug)]
struct UntrustedRequestRec {
    request_id: String,
    requester_peer_id: String,
    group: String,
    is_own_device: bool,
    state: SubShareRequestState,
    mode: Option<SubShareMode>,
    created_at_unix: u64,
    updated_at_unix: u64,
}

#[derive(Debug)]
struct UntrustedGrantRec {
    grant_id: String,
    peer_id: String,
    group: String,
    mode: SubShareMode,
    is_own_device: bool,
    delivered_node_names: Vec<String>,
    url_stripped: bool,
    subscription_url_included: bool,
    granted_at_unix: u64,
}

fn parse_share_mode(s: &str) -> Result<SubShareMode, ConfigError> {
    match s {
        "nodes_only" => Ok(SubShareMode::NodesOnly),
        "full" => Ok(SubShareMode::Full),
        "reject" => Ok(SubShareMode::Reject),
        _ => Err(ConfigError::ParseError("invalid SubShareMode".to_string())),
    }
}

fn parse_req_state(s: &str) -> Result<SubShareRequestState, ConfigError> {
    match s {
        "pending" => Ok(SubShareRequestState::Pending),
        "approved_nodes_only" => Ok(SubShareRequestState::ApprovedNodesOnly),
        "approved_full" => Ok(SubShareRequestState::ApprovedFull),
        "rejected" => Ok(SubShareRequestState::Rejected),
        "revoked" => Ok(SubShareRequestState::Revoked),
        _ => Err(ConfigError::ParseError(
            "invalid SubShareRequestState".to_string(),
        )),
    }
}

fn parse_sub_share_dto(raw: &[u8]) -> Result<UntrustedSubShareFile, ConfigError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    let me = |e: GuardrailError| ConfigError::ParseError(e.to_string());
    let obj = crate::JsonObj::from_value(&val, false).map_err(me)?;
    let version = obj.req_u32("version").map_err(me)?;
    let next_seq = obj.opt_u64("next_seq").map_err(me)?.unwrap_or(0);
    let mut requests = Vec::new();
    if let Some(arr) = obj.get("requests").and_then(Value::as_array) {
        for item in arr {
            let o = crate::JsonObj::from_value(item, false).map_err(me)?;
            let mode = match o.opt_str("mode").map_err(me)? {
                Some(s) => Some(parse_share_mode(&s)?),
                None => None,
            };
            requests.push(UntrustedRequestRec {
                request_id: o.req_str("request_id").map_err(me)?,
                requester_peer_id: o.req_str("requester_peer_id").map_err(me)?,
                group: o.req_str("group").map_err(me)?,
                is_own_device: o.opt_bool("is_own_device").map_err(me)?.unwrap_or(false),
                state: parse_req_state(&o.req_str("state").map_err(me)?)?,
                mode,
                created_at_unix: o.opt_u64("created_at_unix").map_err(me)?.unwrap_or(0),
                updated_at_unix: o.opt_u64("updated_at_unix").map_err(me)?.unwrap_or(0),
            });
        }
    }
    let mut grants = Vec::new();
    if let Some(arr) = obj.get("grants").and_then(Value::as_array) {
        for item in arr {
            let o = crate::JsonObj::from_value(item, false).map_err(me)?;
            grants.push(UntrustedGrantRec {
                grant_id: o.req_str("grant_id").map_err(me)?,
                peer_id: o.req_str("peer_id").map_err(me)?,
                group: o.req_str("group").map_err(me)?,
                mode: parse_share_mode(&o.req_str("mode").map_err(me)?)?,
                is_own_device: o.opt_bool("is_own_device").map_err(me)?.unwrap_or(false),
                delivered_node_names: o
                    .opt_str_vec("delivered_node_names")
                    .map_err(me)?
                    .unwrap_or_default(),
                url_stripped: o.opt_bool("url_stripped").map_err(me)?.unwrap_or(false),
                subscription_url_included: o
                    .opt_bool("subscription_url_included")
                    .map_err(me)?
                    .unwrap_or(false),
                granted_at_unix: o.opt_u64("granted_at_unix").map_err(me)?.unwrap_or(0),
            });
        }
    }
    Ok(UntrustedSubShareFile {
        version,
        next_seq,
        requests,
        grants,
    })
}

fn is_valid_sub_share_bytes(raw: &[u8]) -> bool {
    parse_sub_share_dto(raw).is_ok()
}

/// Atomically persist `SubShareStore` (`0600` + `O_NOFOLLOW` + `.bak` rotation).
pub fn save_sub_share_store_atomic(path: &Path, store: &SubShareStore) -> Result<(), ConfigError> {
    let body = crate::to_pretty_json_string(&PersistedSubShareOut {
        version: 1,
        next_seq: store.next_seq,
        requests: &store.requests,
        grants: &store.grants,
    })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_sub_share_bytes)
}

/// Load `SubShareStore` with RSI #09 `.bak` recovery and secondary sanitization.
pub fn load_sub_share_store_with_recovery(
    path: &Path,
) -> Result<(SubShareStore, LoadRecoveryMeta), ConfigError> {
    crate::config::persistence::load_file_with_bak_recovery(
        path,
        "primary sub-share file missing",
        SubShareStore::default,
        parse_sub_share_file,
    )
}

fn parse_sub_share_file(path: &Path) -> Result<(SubShareStore, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let dto = parse_sub_share_dto(&raw)?;
    let mut sanitized = 0usize;
    let mut requests = Vec::new();
    for r in dto.requests.into_iter().take(MAX_SUB_SHARE_REQUESTS) {
        let (rid, c1) = sanitize_control_text(&r.request_id);
        let (pid, c2) = sanitize_control_text(&r.requester_peer_id);
        let (grp, c3) = sanitize_control_text(&r.group);
        if c1 || c2 || c3 {
            sanitized += 1;
        }
        if rid.is_empty() || pid.is_empty() || grp.is_empty() {
            sanitized += 1;
            continue;
        }
        requests.push(SubShareRequestRecord {
            request_id: rid,
            requester_peer_id: pid,
            group: grp,
            is_own_device: r.is_own_device,
            state: r.state,
            mode: r.mode,
            created_at_unix: r.created_at_unix,
            updated_at_unix: r.updated_at_unix,
        });
    }
    let mut grants = Vec::new();
    for g in dto.grants.into_iter().take(MAX_SUB_SHARE_GRANTS) {
        let (gid, c1) = sanitize_control_text(&g.grant_id);
        let (pid, c2) = sanitize_control_text(&g.peer_id);
        let (grp, c3) = sanitize_control_text(&g.group);
        if c1 || c2 || c3 {
            sanitized += 1;
        }
        if gid.is_empty() || pid.is_empty() || grp.is_empty() || g.mode == SubShareMode::Reject {
            sanitized += 1;
            continue;
        }
        grants.push(SubShareGrantRecord {
            grant_id: gid,
            peer_id: pid,
            group: grp,
            mode: g.mode,
            is_own_device: g.is_own_device,
            delivered_node_names: g.delivered_node_names,
            url_stripped: g.mode == SubShareMode::NodesOnly || g.url_stripped,
            subscription_url_included: g.mode == SubShareMode::Full && g.subscription_url_included,
            granted_at_unix: g.granted_at_unix,
        });
    }
    Ok((
        SubShareStore {
            next_seq: dto.next_seq,
            requests,
            grants,
        },
        sanitized,
    ))
}

/// Seal a full-mode subscription sync URL into a nonce-randomized authenticated encrypted bundle
/// so plaintext URLs/tokens never leak in wire logs or audit entries.
pub fn seal_full_sync_bundle(
    key: &[u8; 32],
    peer_id: &str,
    group: &str,
    fetch_url: &str,
) -> Result<String, GuardrailError> {
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce)
        .map_err(|_| GuardrailError::invalid_argument("rng", "OS CSPRNG failure"))?;
    let pt = fetch_url.as_bytes();
    let mut ct = vec![0u8; pt.len()];
    apply_keystream(key, &nonce, peer_id, group, pt, &mut ct);
    let mac = compute_bundle_mac(key, &nonce, peer_id, group, &ct);
    let mut out = Vec::with_capacity(16 + 32 + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&mac);
    out.extend_from_slice(&ct);
    Ok(URL_SAFE_NO_PAD.encode(out))
}

/// Authenticate & decrypt a full-mode subscription sync bundle.
pub fn unseal_full_sync_bundle(
    key: &[u8; 32],
    peer_id: &str,
    group: &str,
    bundle_b64: &str,
) -> Result<String, GuardrailError> {
    let raw = URL_SAFE_NO_PAD
        .decode(bundle_b64.as_bytes())
        .map_err(|_| GuardrailError::invalid_argument("bundle", "invalid base64url bundle"))?;
    if raw.len() < 48 {
        return Err(GuardrailError::invalid_argument(
            "bundle",
            "truncated sync bundle",
        ));
    }
    let mut nonce = [0u8; 16];
    nonce.copy_from_slice(&raw[..16]);
    let tag = &raw[16..48];
    let ct = &raw[48..];
    let expected = compute_bundle_mac(key, &nonce, peer_id, group, ct);
    let mut diff = 0u8;
    for (&a, &b) in tag.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return Err(GuardrailError::unauthorized(
            "bundle",
            "sync bundle authentication failed",
        ));
    }
    let mut pt = vec![0u8; ct.len()];
    apply_keystream(key, &nonce, peer_id, group, ct, &mut pt);
    String::from_utf8(pt)
        .map_err(|_| GuardrailError::invalid_argument("bundle", "invalid utf8 in sync bundle"))
}

fn apply_keystream(
    key: &[u8; 32],
    nonce: &[u8; 16],
    peer_id: &str,
    group: &str,
    src: &[u8],
    dst: &mut [u8],
) {
    let mut counter = 0u32;
    let mut offset = 0usize;
    while offset < src.len() {
        let mut h = Sha256::new();
        h.update(b"flx-sub-sync-ctr-v1:");
        h.update(key);
        h.update(nonce);
        h.update(peer_id.as_bytes());
        h.update(b"\0");
        h.update(group.as_bytes());
        h.update(counter.to_be_bytes());
        let block = h.finalize();
        let take = (src.len() - offset).min(32);
        for i in 0..take {
            dst[offset + i] = src[offset + i] ^ block[i];
        }
        offset += take;
        counter = counter.wrapping_add(1);
    }
}

fn compute_bundle_mac(
    key: &[u8; 32],
    nonce: &[u8; 16],
    peer_id: &str,
    group: &str,
    ct: &[u8],
) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"flx-sub-sync-mac-v1:");
    h.update(key);
    h.update(nonce);
    h.update(peer_id.as_bytes());
    h.update(b"\0");
    h.update(group.as_bytes());
    h.update(b"\0");
    h.update(ct);
    h.finalize().into()
}
