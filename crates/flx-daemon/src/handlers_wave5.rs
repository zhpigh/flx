//! Wave 5 Daemon RPC handlers:
//! - `heal.run`: One-click self-healing ladder + Captive Portal + PMTU + DNS heal
//! - `mesh.status` / `mesh.peers` / `mesh.expose`: Zero-config universal mesh + PortExposureAcl

use std::net::SocketAddr;
use std::time::Duration;

use flx_core::{GuardrailError, OutboundProtocol};
use flx_heal::{EscalationCandidate, HealRequest, HealState};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::runtime::DaemonRuntime;

const MAX_HEAL_TIMEOUT_MS: u64 = 15_000;

pub(crate) async fn handle_heal_run(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "heal.run", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("heal run");

    // Hard P1-1 / L-010 taint guard: UntrustedExternal cannot invoke heal.run or alter Kill Switch.
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "heal.run",
                reason,
                "untrusted_external cannot run self-heal or alter global kill switch state",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "heal.run", err);
    }

    let Some(target) = p
        .get("target")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return err_env(
            catalog,
            locale_pref,
            "heal.run",
            GuardrailError::invalid_argument("target", "missing target host:port or URL"),
        );
    };

    let timeout_ms = p
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(1500)
        .clamp(50, MAX_HEAL_TIMEOUT_MS);
    let min_kbps = p
        .get("min_throughput_kbps")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(100);

    let custom_candidates = parse_candidates_param(p);
    let used_custom_candidates = !custom_candidates.is_empty();
    let profile_node_names: Vec<String> = rt
        .cp
        .list_nodes()
        .await
        .into_iter()
        .filter(|n| {
            !matches!(
                n.protocol,
                OutboundProtocol::Direct | OutboundProtocol::Reject
            )
        })
        .map(|n| n.name)
        .collect();
    let candidates = if used_custom_candidates {
        custom_candidates
    } else {
        build_default_candidates(rt, target).await
    };

    let mut req = HealRequest::simple(target, candidates);
    req.probe_timeout = Duration::from_millis(timeout_ms);
    req.min_throughput_kbps = min_kbps;

    if let Some(addr_str) = p.get("captive_portal_probe_addr").and_then(Value::as_str)
        && let Ok(sa) = addr_str.parse::<SocketAddr>()
    {
        let host = p
            .get("captive_portal_probe_host")
            .and_then(Value::as_str)
            .unwrap_or("connectivitycheck.gstatic.com")
            .to_string();
        req.captive_portal_probe = Some((sa, host));
    }
    if let Some(pmtu_str) = p.get("pmtu_probe_addr").and_then(Value::as_str)
        && let Ok(sa) = pmtu_str.parse::<SocketAddr>()
    {
        let init_mtu = p
            .get("initial_mtu")
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok())
            .unwrap_or(1420);
        req.pmtu_probe = Some((sa, init_mtu));
    }

    let report = {
        let mut engine = rt.heal.write().await;
        engine.run_heal(&req, Some(&rt.kill_switch)).await
    };

    // P1-1 / L-008: Only update global Kill Switch health via authoritative ControlPlane audit
    // when healing verified a configured profile node (NEVER via caller-injected custom candidates).
    let winner_is_profile_node = !used_custom_candidates
        && report
            .winning_candidate
            .as_ref()
            .is_some_and(|w| profile_node_names.contains(w));
    if report.state == HealState::HealthyVerified
        && winner_is_profile_node
        && !rt.kill_switch.status().tunnel_healthy
    {
        match rt
            .cp
            .set_kill_switch_with_context(&actor, None, Some(true), reason, &ctx)
            .await
        {
            Ok((_ver, effective_armed)) => {
                rt.kill_switch.set_armed(effective_armed);
                rt.kill_switch.set_tunnel_healthy(true);
            }
            Err(err) => return err_env(catalog, locale_pref, "heal.run", err),
        }
    }

    let st = rt.cp.status().await;

    ok_env(
        catalog,
        locale_pref,
        "heal.run",
        json!({
            "state_version": st.state_version,
            "report": report,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_mesh_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let mesh = rt.mesh.read().await.status_snapshot();
    ok_env(
        catalog,
        locale_pref,
        "mesh.status",
        json!({
            "state_version": st.state_version,
            "mesh": mesh,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_mesh_peers(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let peers = rt.mesh.read().await.list_peers();
    ok_env(
        catalog,
        locale_pref,
        "mesh.peers",
        json!({
            "state_version": st.state_version,
            "peers": peers,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_mesh_expose(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "mesh.expose", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("mesh port expose");

    // Hard L-010 taint guard: UntrustedExternal is NEVER allowed to expose local mesh ports.
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "mesh.expose",
                reason,
                "untrusted_external cannot expose local ports on mesh",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "mesh.expose", err);
    }

    let Some(port) = p
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v > 0)
    else {
        return err_env(
            catalog,
            locale_pref,
            "mesh.expose",
            GuardrailError::invalid_argument("port", "port must be 1..=65535"),
        );
    };

    let allow_high_risk = p
        .get("allow_high_risk")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if allow_high_risk && actor.is_ai() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "mesh.expose",
                reason,
                "AI actor cannot override PortExposureAcl high-risk port denial",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "mesh.expose", err);
    }

    let allowed_peers: Vec<String> = p
        .get("allowed_peers")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let label = p
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("mesh-service")
        .to_string();

    let rule = {
        let mut mesh = rt.mesh.write().await;
        match mesh.expose_port(port, allowed_peers, label, allow_high_risk) {
            Ok(r) => r,
            Err(e) => {
                return err_env(
                    catalog,
                    locale_pref,
                    "mesh.expose",
                    GuardrailError::tainted("mesh.expose", &e.to_string()),
                );
            }
        }
    };

    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "mesh_expose",
            reason,
            format!("port={port},peers={}", rule.allowed_peers.len()),
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "mesh.expose",
            json!({
                "state_version": state_version,
                "exposed": rule,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &state_version.to_string())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "mesh.expose", err),
    }
}

fn parse_candidates_param(p: &Value) -> Vec<EscalationCandidate> {
    let Some(arr) = p.get("candidates").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(addr_s) = item.get("addr").and_then(Value::as_str) else {
            continue;
        };
        let Ok(addr) = addr_s.parse::<SocketAddr>() else {
            continue;
        };
        let tier = item
            .get("tier")
            .and_then(Value::as_str)
            .unwrap_or("direct")
            .to_ascii_lowercase();
        let proto = item
            .get("protocol")
            .and_then(Value::as_str)
            .unwrap_or(tier.as_str());
        let cand = match tier.as_str() {
            "udp_quic" | "udp" => EscalationCandidate::udp_quic(name, proto, addr),
            "tcp_tls" | "tls" => {
                let frag = item
                    .get("fragment_bytes")
                    .and_then(Value::as_u64)
                    .map(|v| v as usize);
                EscalationCandidate::tcp_tls(name, proto, addr, frag)
            }
            "relay_443" | "relay" => {
                let is_primary = item
                    .get("is_primary")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                EscalationCandidate::relay_443(name, proto, addr, is_primary)
            }
            _ => EscalationCandidate::direct(name, addr),
        };
        out.push(cand);
    }
    out
}

async fn build_default_candidates(rt: &DaemonRuntime, target: &str) -> Vec<EscalationCandidate> {
    let mut out = Vec::new();
    if let Ok(sa) = target.parse::<SocketAddr>() {
        out.push(EscalationCandidate::direct("direct-target", sa));
    } else if let Ok(mut addrs) = tokio::net::lookup_host(target).await
        && let Some(sa) = addrs.next()
    {
        out.push(EscalationCandidate::direct("direct-resolved", sa));
    }
    for node in rt.cp.list_nodes().await {
        if matches!(
            node.protocol,
            OutboundProtocol::Direct | OutboundProtocol::Reject
        ) {
            continue;
        }
        if let Ok(sa) = format!("{}:{}", node.server, node.port).parse::<SocketAddr>() {
            let cand = match node.protocol {
                OutboundProtocol::Hysteria2
                | OutboundProtocol::Tuic
                | OutboundProtocol::WireGuard => {
                    EscalationCandidate::udp_quic(node.name, node.protocol.as_str(), sa)
                }
                _ => EscalationCandidate::tcp_tls(node.name, node.protocol.as_str(), sa, Some(64)),
            };
            out.push(cand);
        }
    }
    out
}
