//! Wave 13A single-kernel Unified Anti-Leak DNS & Fake-IP JSON-RPC handlers
//! (`dns.resolve` and `dns.stats`).
//!
//! Enforces L-010 fail-closed `parse_plane_context` and `UntrustedExternal` taint isolation on
//! Fake-IP-mutating `dns.resolve`, prunes stale Mesh peers on sync (P2-3), and emits only
//! RSI #06 (L-017) Serialize-only wire structs.

use flx_core::GuardrailError;
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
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
