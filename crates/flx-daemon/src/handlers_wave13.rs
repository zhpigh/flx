//! Wave 13A single-kernel Unified Anti-Leak DNS & Fake-IP JSON-RPC handlers
//! (`dns.resolve` and `dns.stats`).
//!
//! Enforces L-010 fail-closed `parse_plane_context` and `UntrustedExternal` taint isolation on
//! Fake-IP-mutating `dns.resolve`, prunes stale Mesh peers on sync (P2-3), and emits only
//! RSI #06 (L-017) Serialize-only wire structs.

use flx_core::cjson as json;
use flx_core::{
    CryptoSuiteId, DnsResolutionSource, DnsResolveOutcome, DnsUpstreamRoute, GuardrailError,
    is_magic_flx_domain, normalize_dns_host,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{
    DEFAULT_FEC_DATA_SHARDS, DEFAULT_FEC_PARITY_SHARDS, MAX_ONION_HOPS, PERSONAL_CIRCLE_ID,
};
use flx_proto::{DEFAULT_SHAPING_BUCKETS, global_dialer_registry};
use serde::Serialize;
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::ok_connected;
use crate::handlers_wave73_dns_eval::classify_split_route;
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::validate_circle_id;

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

pub(crate) async fn handle_wave13_rpc(
    op: u8,
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    match op {
        0 => {
            let domain_opt = p
                .get("domain")
                .or_else(|| p.get("host"))
                .and_then(Value::as_str);
            if let Err(env) = crate::handlers_util::parse_trusted_ctx(
                rt,
                catalog,
                locale_pref,
                p,
                ("dns.resolve", domain_opt.unwrap_or("<missing>")),
                "untrusted_external cannot invoke Fake-IP mutating dns.resolve",
            )
            .await
            {
                return env;
            }
            let Some(raw_domain) = domain_opt.filter(|s| !s.is_empty()) else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    "dns.resolve",
                    "domain",
                    "missing or non-string domain",
                );
            };
            let circle_id = match p.get("circle_id") {
                None | Some(Value::Null) => None,
                Some(Value::String(raw)) => match validate_circle_id(raw) {
                    Ok(cid) => Some(cid),
                    Err(err) => return err_env(catalog, locale_pref, "dns.resolve", err),
                },
                Some(_) => {
                    return crate::handlers_util::invalid_arg_env(
                        catalog,
                        locale_pref,
                        "dns.resolve",
                        "circle_id",
                        "circle_id must be a string",
                    );
                }
            };
            sync_mesh_dns_records(rt).await;
            let status = rt.cp_status().await;
            let sv = status.state_version;
            if let Ok(canonical) = normalize_dns_host(raw_domain)
                && is_magic_flx_domain(&canonical)
            {
                let eff_circle = circle_id.as_deref().unwrap_or(PERSONAL_CIRCLE_ID);
                let dec = classify_split_route(rt, &canonical, eff_circle).await;
                if dec.magic_dns_allowed
                    && let Some(ip) = dec.resolved_ip.as_deref().and_then(|s| s.parse().ok())
                {
                    let outcome = DnsResolveOutcome::local_hit(
                        raw_domain,
                        canonical,
                        DnsResolutionSource::MeshPrivate,
                        DnsUpstreamRoute::LocalPrivate,
                        ip,
                        false,
                        rt.dns.config().default_ttl_secs,
                    );
                    return ok_connected(
                        catalog,
                        locale_pref,
                        "dns.resolve",
                        sv,
                        json!({
                            "state_version": sv,
                            "circle_id": eff_circle,
                            "magic_dns": true,
                            "resolution": outcome,
                        }),
                    );
                }
                return err_env(
                    catalog,
                    locale_pref,
                    "dns.resolve",
                    GuardrailError::not_found(&canonical),
                );
            }
            match rt.dns.resolve_for_mode(raw_domain, status.mode) {
                Ok(outcome) => ok_connected(
                    catalog,
                    locale_pref,
                    "dns.resolve",
                    sv,
                    json!({ "state_version": sv, "resolution": outcome }),
                ),
                Err(err) => err_env(catalog, locale_pref, "dns.resolve", err),
            }
        }
        1 => {
            if let Err(err) = parse_plane_context(p) {
                return err_env(catalog, locale_pref, "dns.stats", err);
            }
            sync_mesh_dns_records(rt).await;
            let sv = rt.state_version().await;
            let stats = rt.dns.stats();
            let watchdog = rt.dns.watchdog_snapshot();
            ok_connected(
                catalog,
                locale_pref,
                "dns.stats",
                sv,
                json!({ "state_version": sv, "dns": stats, "watchdog": watchdog }),
            )
        }
        _ => {
            if let Err(err) = parse_plane_context(p) {
                return err_env(catalog, locale_pref, "privacy.posture", err);
            }
            let sv = rt.state_version().await;
            let dns_stats = rt.dns.stats();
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
                wireguard_registered: global_dialer_registry().get("wireguard").is_some(),
            };
            ok_connected(
                catalog,
                locale_pref,
                "privacy.posture",
                sv,
                json!({ "state_version": sv, "posture": posture }),
            )
        }
    }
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
