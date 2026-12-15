//! Wave 13A single-kernel Unified Anti-Leak DNS & Fake-IP JSON-RPC handlers
//! (`dns.resolve` and `dns.stats`).
//!
//! All emitted wire structs (`DnsResolveOutcome`, `DnsEngineStats`, `DnsResolutionSource`,
//! `DnsUpstreamRoute`) enforce RSI #06 (L-017) Serialize-only invariants.

use flx_core::GuardrailError;
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env};
use crate::runtime::DaemonRuntime;

/// Synchronize live Mesh local/peer identities into `UnifiedDnsEngine`'s `*.flx.mesh` table.
pub(crate) async fn sync_mesh_dns_records(rt: &DaemonRuntime) {
    let mesh = rt.mesh.read().await;
    let status = mesh.status_snapshot();
    let _ = rt.dns.register_mesh_peer("local", status.local_virtual_ip);
    let _ = rt
        .dns
        .register_mesh_peer(&status.local_node_id, status.local_virtual_ip);
    for peer in mesh.list_peers() {
        let vip = peer.identity.virtual_ip;
        if !peer.identity.hostname.trim().is_empty() {
            let _ = rt.dns.register_mesh_peer(&peer.identity.hostname, vip);
        }
        if !peer.identity.node_id.trim().is_empty() {
            let _ = rt.dns.register_mesh_peer(&peer.identity.node_id, vip);
        }
    }
}

pub(crate) async fn handle_dns_resolve(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let raw_domain = match p.get("domain").or_else(|| p.get("host")) {
        Some(Value::String(s)) if !s.trim().is_empty() => s.as_str(),
        _ => {
            return err_env(
                catalog,
                locale_pref,
                "dns.resolve",
                GuardrailError::invalid_argument("domain", "missing or non-string domain"),
            );
        }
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
) -> ResponseEnvelope {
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
