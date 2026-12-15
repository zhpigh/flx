//! Authenticated bundle encryption and RSI #09 `0600` `.bak` persistence for `SubShareStore`.

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{
    ConfigError, LoadRecoveryMeta, backup_path_for, is_permission_refusal, path_exists_nofollow,
    read_regular_file_nofollow, sanitize_control_text, write_atomic_restricted_file_checked,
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

#[derive(Debug, Deserialize)]
struct UntrustedSubShareFile {
    #[allow(dead_code)]
    version: u32,
    #[serde(default)]
    next_seq: u64,
    #[serde(default)]
    requests: Vec<UntrustedRequestRec>,
    #[serde(default)]
    grants: Vec<UntrustedGrantRec>,
}

#[derive(Debug, Deserialize)]
struct UntrustedRequestRec {
    request_id: String,
    requester_peer_id: String,
    group: String,
    #[serde(default)]
    is_own_device: bool,
    state: SubShareRequestState,
    #[serde(default)]
    mode: Option<SubShareMode>,
    #[serde(default)]
    created_at_unix: u64,
    #[serde(default)]
    updated_at_unix: u64,
}

#[derive(Debug, Deserialize)]
struct UntrustedGrantRec {
    grant_id: String,
    peer_id: String,
    group: String,
    mode: SubShareMode,
    #[serde(default)]
    is_own_device: bool,
    #[serde(default)]
    delivered_node_names: Vec<String>,
    #[serde(default)]
    url_stripped: bool,
    #[serde(default)]
    subscription_url_included: bool,
    #[serde(default)]
    granted_at_unix: u64,
}

fn is_valid_sub_share_bytes(raw: &[u8]) -> bool {
    serde_json::from_slice::<UntrustedSubShareFile>(raw).is_ok()
}

/// Atomically persist `SubShareStore` (`0600` + `O_NOFOLLOW` + `.bak` rotation).
pub fn save_sub_share_store_atomic(path: &Path, store: &SubShareStore) -> Result<(), ConfigError> {
    let body = serde_json::to_string_pretty(&PersistedSubShareOut {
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
    let bak = backup_path_for(path);
    if !path_exists_nofollow(path) {
        if path_exists_nofollow(&bak) {
            let (store, sanitized_fields) = parse_sub_share_file(&bak)?;
            return Ok((
                store,
                LoadRecoveryMeta {
                    recovered_from_backup: true,
                    primary_error: Some("primary sub-share file missing".to_string()),
                    sanitized_fields,
                },
            ));
        }
        return Ok((SubShareStore::default(), LoadRecoveryMeta::default()));
    }
    match parse_sub_share_file(path) {
        Ok((store, sanitized_fields)) => Ok((
            store,
            LoadRecoveryMeta {
                recovered_from_backup: false,
                primary_error: None,
                sanitized_fields,
            },
        )),
        Err(primary_err) => {
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
                && let Ok((store, sanitized_fields)) = parse_sub_share_file(&bak)
            {
                return Ok((
                    store,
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

fn parse_sub_share_file(path: &Path) -> Result<(SubShareStore, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let dto: UntrustedSubShareFile = serde_json::from_slice(&raw)?;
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
