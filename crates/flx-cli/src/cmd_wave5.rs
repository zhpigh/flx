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
