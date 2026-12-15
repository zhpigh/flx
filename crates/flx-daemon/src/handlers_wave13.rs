//! Wave 13A single-kernel Unified Anti-Leak DNS & Fake-IP JSON-RPC handlers
//! (`dns.resolve` and `dns.stats`).
//!
//! Enforces L-010 fail-closed `parse_plane_context` and `UntrustedExternal` taint isolation on
//! Fake-IP-mutating `dns.resolve`, prunes stale Mesh peers on sync (P2-3), and emits only
//! RSI #06 (L-017) Serialize-only wire structs.

use flx_core::{CryptoSuiteId, GuardrailError};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_mesh::{DEFAULT_FEC_DATA_SHARDS, DEFAULT_FEC_PARITY_SHARDS, MAX_ONION_HOPS};
use flx_proto::{DEFAULT_SHAPING_BUCKETS, global_dialer_registry};
use serde::Serialize;
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::runtime::DaemonRuntime;

/// Synchronize live Mesh local/peer identities into `UnifiedDnsEngine` and prune removed peers.
pub(crate) async fn sync_mesh_dns_records(rt: &DaemonRuntime) {
    let mesh = rt.mesh.read().await;
    let status = mesh.status_snapshot();
    let mut records = vec![
        ("local".to_string(), status.local_virtual_ip),
        (status.local_node_id, status.local_virtual_ip),
    ];
    for peer in mesh.list_peers() {
        let vip = peer.identity.virtual_ip;
        if !peer.identity.hostname.trim().is_empty() {
            records.push((peer.identity.hostname, vip));
        }
        if !peer.identity.node_id.trim().is_empty() {
            records.push((peer.identity.node_id, vip));
        }
    }
    rt.dns.sync_mesh_peers(&records);
}

pub(crate) async fn handle_dns_resolve(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "dns.resolve", err),
    };
    let domain_opt = p
        .get("domain")
        .or_else(|| p.get("host"))
        .and_then(Value::as_str);
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "dns.resolve",
                domain_opt.unwrap_or("<missing>"),
                "untrusted_external cannot invoke Fake-IP mutating dns.resolve",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "dns.resolve", err);
    }
    let Some(raw_domain) = domain_opt.filter(|s| !s.is_empty()) else {
        return err_env(
            catalog,
            locale_pref,
            "dns.resolve",
            GuardrailError::invalid_argument("domain", "missing or non-string domain"),
        );
    };

    sync_mesh_dns_records(rt).await;
    let state_version = rt.cp.status().await.state_version;
    match rt.dns.resolve(raw_domain) {
        Ok(outcome) => ok_env(
            catalog,
            locale_pref,
            "dns.resolve",
            json!({
                "state_version": state_version,
                "resolution": outcome,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &state_version.to_string())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "dns.resolve", err),
    }
}

pub(crate) async fn handle_dns_stats(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "dns.stats", err);
    }
    sync_mesh_dns_records(rt).await;
    let state_version = rt.cp.status().await.state_version;
    let stats = rt.dns.stats();
    ok_env(
        catalog,
        locale_pref,
        "dns.stats",
        json!({
            "state_version": state_version,
            "dns": stats,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &state_version.to_string())]),
    )
}

/// Read-only FLX-100 century privacy & anti-tracking posture snapshot (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrivacyPostureSnapshot {
    pub ratchet_ready: bool,
    pub zero_oracle_enabled: bool,
    pub onion_max_hops: u8,
    pub fec_capable: bool,
    pub crypto_suites: Vec<CryptoSuiteId>,
    pub fake_ip_active: bool,
    pub shaping_buckets: Vec<usize>,
    pub fec_default_profile: String,
    pub wireguard_registered: bool,
}

pub(crate) async fn handle_privacy_posture(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "privacy.posture", err);
    }
    let state_version = rt.cp.status().await.state_version;
    let dns_stats = rt.dns.stats();
    let wireguard_registered = global_dialer_registry().get("wireguard").is_some();
    let posture = PrivacyPostureSnapshot {
        ratchet_ready: true,
        zero_oracle_enabled: true,
        onion_max_hops: MAX_ONION_HOPS as u8,
        fec_capable: true,
        crypto_suites: vec![
            CryptoSuiteId::X25519ChaCha20Blake3,
            CryptoSuiteId::X25519MlKem1024Hybrid,
            CryptoSuiteId::NoiseIkPsk2,
            CryptoSuiteId::Tls13Standard,
            CryptoSuiteId::StreamAead,
        ],
        fake_ip_active: dns_stats.fake_ip_capacity > 0,
        shaping_buckets: DEFAULT_SHAPING_BUCKETS.to_vec(),
        fec_default_profile: format!(
            "k{}_m{}_gf256_cauchy",
            DEFAULT_FEC_DATA_SHARDS, DEFAULT_FEC_PARITY_SHARDS
        ),
        wireguard_registered,
    };
    ok_env(
        catalog,
        locale_pref,
        "privacy.posture",
        json!({
            "state_version": state_version,
            "posture": posture,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &state_version.to_string())]),
    )
}
