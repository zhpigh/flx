use flx_core::cjson as json;
use serde_json::Value;

use crate::args::{IntentCommands, LiquidCommands, MeshCommands, RouteCommands, SysproxyCommands};

pub(crate) fn build_heal_rpc(
    target: String,
    timeout_ms: u64,
    min_kbps: u32,
) -> (&'static str, Value) {
    (
        "heal.run",
        json!({
            "target": target,
            "timeout_ms": timeout_ms,
            "min_throughput_kbps": min_kbps,
            "actor_kind": "human",
            "actor_id": "cli"
        }),
    )
}

pub(crate) fn build_mesh_rpc(action: MeshCommands) -> (&'static str, Value) {
    match action {
        MeshCommands::Status => ("mesh.status", json!({})),
        MeshCommands::Peers => ("mesh.peers", json!({})),
        MeshCommands::Expose {
            port,
            allowed_peers,
            label,
            actor,
            allow_high_risk,
        } => (
            "mesh.expose",
            json!({
                "port": port,
                "allowed_peers": allowed_peers,
                "label": label,
                "allow_high_risk": allow_high_risk,
                "actor_kind": actor,
                "actor_id": "cli",
                "reason": "cli mesh expose"
            }),
        ),
        MeshCommands::PathStatus { peer_id, circle_id } => {
            let mut pairs: Vec<(&str, Value)> = Vec::with_capacity(2);
            if let Some(pid) = peer_id {
                pairs.push(("peer_id", Value::String(pid)));
            }
            if let Some(cid) = circle_id {
                pairs.push(("circle_id", Value::String(cid)));
            }
            ("mesh.path_status", flx_core::json_obj(&mut pairs))
        }
        MeshCommands::PathProbe {
            peer_id,
            circle_id,
            direct_addr,
            relay_addr,
            probe_rounds,
        } => {
            let mut pairs: Vec<(&str, Value)> = vec![("peer_id", Value::String(peer_id))];
            if let Some(cid) = circle_id {
                pairs.push(("circle_id", Value::String(cid)));
            }
            if let Some(addr) = direct_addr {
                pairs.push(("direct_addr", Value::String(addr)));
            }
            if let Some(addr) = relay_addr {
                pairs.push(("relay_addr", Value::String(addr)));
            }
            if let Some(rounds) = probe_rounds {
                pairs.push(("probe_rounds", Value::from(rounds)));
            }
            ("mesh.path_probe", flx_core::json_obj(&mut pairs))
        }
    }
}

pub(crate) fn build_intent_rpc(action: IntentCommands) -> (&'static str, Value) {
    match action {
        IntentCommands::Connect {
            target,
            region,
            capability,
            qos,
            max_latency_ms,
            ttl,
            actor,
            reason,
        } => (
            "intent.connect",
            json!({
                "target": target,
                "preferred_region": region,
                "capability": capability,
                "qos_class": qos,
                "max_latency_ms": max_latency_ms,
                "ttl_secs": ttl,
                "actor_kind": actor,
                "actor_id": "cli",
                "reason": reason
            }),
        ),
    }
}

pub(crate) fn build_sysproxy_rpc(action: SysproxyCommands) -> (&'static str, Value) {
    match action {
        SysproxyCommands::Status { .. } => ("sysproxy.status", json!({})),
        SysproxyCommands::Restore { .. } => (
            "sysproxy.restore",
            json!({
                "actor_kind": "human",
                "actor_id": "cli",
                "reason": "cli sysproxy restore"
            }),
        ),
    }
}

pub(crate) fn build_liquid_rpc(action: LiquidCommands) -> (&'static str, Value) {
    match action {
        LiquidCommands::Status => ("liquid.status", json!({})),
        LiquidCommands::Route { target, qos } => (
            "liquid.route",
            json!({ "target": target, "qos_class": qos }),
        ),
    }
}

pub(crate) fn build_route_rpc(action: RouteCommands) -> (&'static str, Value) {
    match action {
        RouteCommands::LadderStatus { group_id, scope } => {
            let mut pairs: Vec<(&str, Value)> = Vec::with_capacity(2);
            if let Some(g) = group_id {
                pairs.push(("group_id", Value::String(g)));
            }
            if let Some(s) = scope {
                pairs.push(("scope", Value::String(s)));
            }
            ("route.ladder_status", flx_core::json_obj(&mut pairs))
        }
    }
}
