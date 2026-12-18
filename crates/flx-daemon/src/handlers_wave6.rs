use std::net::SocketAddr;
use std::time::Duration;

use flx_capture::{OsSysProxyDriver, ProxySnapshotFile, probe_tun_capability};
use flx_core::cjson as json;
use flx_core::{GuardrailError, OutboundProtocol, ProbeLatency, filter_routable_proxy_nodes};
use flx_heal::{EscalationCandidate, EscalationTier};
use flx_i18n::{GLOBAL_LOCALE_REGISTRY, LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_proto::BootstrapResolver;
use serde_json::Value;

use crate::handlers::{err_env, ok_env};
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let status_snapshot = rt.cp.status().await;
    let mixed_listen = rt.mixed_status().await.map(|m| m.listen_addr);
    let tun_cap = probe_tun_capability();
    let last_rtt_ms = rt
        .latency_cache
        .read()
        .await
        .get(&status_snapshot.selected_outbound)
        .copied()
        .filter(|&ms| ms >= 1);
    let selected_outbound_latency = rt
        .probe_status_cache
        .read()
        .await
        .get(&status_snapshot.selected_outbound)
        .copied()
        .unwrap_or(ProbeLatency::Untested);
    let sysproxy_enabled = rt
        .sysproxy
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| m.is_active()))
        .unwrap_or(false);
    let nodes = rt.cp.list_nodes().await;
    let reg = rt.cp.dialer_registry();
    let sub_health = rt
        .adaptive_scorer
        .summarize_subscription_health_with_registry(&nodes, &reg);
    let dns_health = rt.dns.watchdog_snapshot();
    let mut facts = flx_core::jval(&status_snapshot);
    if !facts.is_object() {
        facts = flx_core::json_empty_obj();
    }
    if let Some(obj) = facts.as_object_mut() {
        obj.insert(
            "available_themes".into(),
            json!([
                "system",
                "light",
                "dark",
                "midnight",
                "warm-paper",
                "high-contrast"
            ]),
        );
        obj.insert(
            "supported_locales_count".into(),
            json!(GLOBAL_LOCALE_REGISTRY.len()),
        );
        obj.insert("mixed_listen".into(), json!(mixed_listen));
        obj.insert("tun_capability".into(), json!(tun_cap));
        obj.insert("sysproxy_enabled".into(), json!(sysproxy_enabled));
        obj.insert("last_rtt_ms".into(), json!(last_rtt_ms));
        obj.insert(
            "selected_outbound_latency".into(),
            json!(selected_outbound_latency),
        );
        obj.insert(
            "quarantined_count".into(),
            json!(sub_health.quarantined_count),
        );
        obj.insert("healthy_count".into(), json!(sub_health.healthy_count));
        obj.insert("dns_health".into(), json!(dns_health));
    }
    ok_env(
        catalog,
        locale_pref,
        "status",
        facts,
        MessageKey::StatusRunning,
        params(&[
            ("mode", status_snapshot.mode.as_str()),
            ("outbound", &status_snapshot.selected_outbound),
        ]),
    )
}

pub(crate) async fn handle_sysproxy_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let probe = OsSysProxyDriver::default().probe_live();
    let snap_path = rt.sysproxy_snapshot_path();
    let snap_file = ProxySnapshotFile::new(&snap_path);
    let persisted = snap_file.load().ok().flatten();
    let managed_active = rt
        .sysproxy
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| m.is_active()))
        .unwrap_or(false);

    let (probe_ok, probe_val, probe_err) = match probe {
        Ok(p) => (true, flx_core::jval(&p), None),
        Err(e) => (false, Value::Null, Some(e.to_string())),
    };

    ok_connected(
        catalog,
        locale_pref,
        "sysproxy.status",
        st.state_version,
        json!({
            "state_version": st.state_version,
            "managed_active": managed_active,
            "probe_ok": probe_ok,
            "probe": probe_val,
            "probe_error": probe_err,
            "snapshot_path": snap_path.display().to_string(),
            "snapshot_present": persisted.is_some(),
            "snapshot_record": persisted,
            "startup_recovered": rt.sysproxy_startup_recovered(),
        }),
    )
}

pub(crate) async fn handle_sysproxy_restore(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("sysproxy restore");
    let (actor, ctx) = match crate::handlers_util::parse_trusted_ctx(
        rt,
        catalog,
        locale_pref,
        p,
        ("sysproxy.restore", reason),
        "untrusted_external cannot mutate OS system proxy",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };

    match rt.restore_sysproxy() {
        Ok(restored) => {
            let snap_path = rt.sysproxy_snapshot_path();
            let snapshot_present = ProxySnapshotFile::new(&snap_path)
                .load()
                .ok()
                .flatten()
                .is_some();
            match rt
                .cp
                .record_audited_mutation(
                    &actor,
                    "sysproxy_restore",
                    reason,
                    format!("restored={restored},snapshot_present={snapshot_present}"),
                    &ctx,
                )
                .await
            {
                Ok(state_version) => ok_connected(
                    catalog,
                    locale_pref,
                    "sysproxy.restore",
                    state_version,
                    json!({
                        "state_version": state_version,
                        "restored": restored,
                        "snapshot_path": snap_path.display().to_string(),
                        "snapshot_present": snapshot_present,
                    }),
                ),
                Err(err) => err_env(catalog, locale_pref, "sysproxy.restore", err),
            }
        }
        Err(err) => crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "sysproxy.restore",
            "sysproxy",
            &err.to_string(),
        ),
    }
}

/// Maximum number of custom caller-provided candidates accepted by `heal.run`.
pub(crate) const MAX_CUSTOM_HEAL_CANDIDATES: usize = 16;

/// Fail-closed parser for `heal.run` `candidates` parameter (L-010).
///
/// Accepts both serde `snake_case` tier values (e.g. `"relay443"`) and backward-compatible
/// aliases (`"relay_443"`, `"relay"`, `"udp"`, `"tls"`), rejecting unknown or non-string tiers
/// with `InvalidArgument` rather than silently downgrading to `Direct`.
pub(crate) fn parse_candidates_param(
    p: &Value,
) -> Result<Vec<EscalationCandidate>, GuardrailError> {
    let arr = match p.get("candidates") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "candidates",
                "candidates must be a JSON array",
            ));
        }
    };
    if arr.len() > MAX_CUSTOM_HEAL_CANDIDATES {
        return Err(GuardrailError::invalid_argument(
            "candidates",
            "candidates exceeds maximum limit of 16 entries",
        ));
    }
    let mut out = Vec::with_capacity(arr.len());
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
        let tier = match item.get("tier") {
            None | Some(Value::Null) => EscalationTier::Direct,
            Some(Value::String(s)) => EscalationTier::parse_wire(s).ok_or_else(|| {
                GuardrailError::invalid_argument(
                    "candidates[].tier",
                    &format!(
                        "unknown escalation tier '{s}' (expected direct | udp_quic | tcp_tls | relay443 | relay_443)"
                    ),
                )
            })?,
            Some(_) => {
                return Err(GuardrailError::invalid_argument(
                    "candidates[].tier",
                    "candidates[].tier must be a string",
                ));
            }
        };
        let proto = item
            .get("protocol")
            .and_then(Value::as_str)
            .unwrap_or(tier.as_str());
        let cand = match tier {
            EscalationTier::Direct => EscalationCandidate::direct(name, addr),
            EscalationTier::UdpQuic => EscalationCandidate::udp_quic(name, proto, addr),
            EscalationTier::TcpTls => {
                let frag = item
                    .get("fragment_bytes")
                    .and_then(Value::as_u64)
                    .map(|v| v as usize);
                EscalationCandidate::tcp_tls(name, proto, addr, frag)
            }
            EscalationTier::Relay443 => {
                let is_primary = item
                    .get("is_primary")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                EscalationCandidate::relay_443(name, proto, addr, is_primary)
            }
        };
        out.push(cand);
    }
    Ok(out)
}

/// Maximum number of profile proxy candidates probed by default `heal.run`.
pub(crate) const MAX_DEFAULT_HEAL_CANDIDATES: usize = 8;

/// Build bounded default `heal.run` candidates:
/// - Resolves `target` directly with an 800 ms cap (never stalls on dead DNS).
/// - Filters out `direct`/`reject` and airport info placeholder nodes.
/// - Ranks the currently selected outbound first, then lowest recent RTT, taking at most 8 nodes.
pub(crate) async fn build_default_heal_candidates(
    rt: &DaemonRuntime,
    target: &str,
) -> Vec<EscalationCandidate> {
    let mut out = Vec::new();
    if let Ok(sa) = target.parse::<SocketAddr>() {
        out.push(EscalationCandidate::direct("direct-target", sa));
    } else if let Ok(Ok(mut addrs)) =
        tokio::time::timeout(Duration::from_millis(800), tokio::net::lookup_host(target)).await
        && let Some(sa) = addrs.next()
    {
        out.push(EscalationCandidate::direct("direct-resolved", sa));
    }

    let nodes = rt.cp.list_nodes().await;
    let selected = rt.cp.status().await.selected_outbound;
    let latency_cache = rt.latency_cache.read().await.clone();
    let resolver = BootstrapResolver::global();

    let mut by_name: flx_core::VecMap<String, (SocketAddr, OutboundProtocol)> =
        flx_core::VecMap::new();
    let mut candidate_names = Vec::new();
    let mut merged_lat = latency_cache.clone();
    for node in filter_routable_proxy_nodes(&nodes) {
        let sa = if let Ok(sa) = format!("{}:{}", node.server, node.port).parse::<SocketAddr>() {
            sa
        } else if let Some(ip) = resolver.preferred_ip(&node.server) {
            SocketAddr::new(ip, node.port)
        } else {
            continue;
        };
        if let Some(rtt) = node.last_rtt_ms {
            merged_lat.entry(node.name.clone()).or_insert(rtt);
        }
        candidate_names.push(node.name.clone());
        by_name.insert(node.name.clone(), (sa, node.protocol));
    }

    // Rank candidates via AdaptiveNodeScorer (EWMA RTT + jitter + failure penalty + cooldown + hysteresis).
    // If all circuits are currently open, append remaining nodes as last-resort heal probes.
    let mut ordered =
        rt.adaptive_scorer
            .select_with_hysteresis(&candidate_names, Some(&selected), &merged_lat);
    if ordered.len() < MAX_DEFAULT_HEAL_CANDIDATES {
        for name in &candidate_names {
            if !ordered.contains(name) {
                ordered.push(name.clone());
            }
        }
    }
    for name in ordered.into_iter().take(MAX_DEFAULT_HEAL_CANDIDATES) {
        let Some((sa, protocol)) = by_name.get(&name).copied() else {
            continue;
        };
        let cand = match protocol {
            OutboundProtocol::Hysteria2 | OutboundProtocol::Tuic | OutboundProtocol::WireGuard => {
                EscalationCandidate::udp_quic(name, protocol.as_str(), sa)
            }
            _ => EscalationCandidate::tcp_tls(name, protocol.as_str(), sa, Some(64)),
        };
        out.push(cand);
    }
    out
}
