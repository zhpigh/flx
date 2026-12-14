use flx_daemon::DaemonClient;
use flx_i18n::ResponseEnvelope;
use serde_json::json;

use crate::args::{IntentCommands, LiquidCommands, MeshCommands, SysproxyCommands};

pub(crate) async fn execute_heal_cmd(
    client: &DaemonClient,
    target: String,
    timeout_ms: u64,
    min_kbps: u32,
) -> ResponseEnvelope {
    client
        .call(
            "heal.run",
            json!({
                "target": target,
                "timeout_ms": timeout_ms,
                "min_throughput_kbps": min_kbps,
                "actor_kind": "human",
                "actor_id": "cli"
            }),
        )
        .await
}

pub(crate) async fn execute_mesh_cmd(
    client: &DaemonClient,
    action: MeshCommands,
) -> ResponseEnvelope {
    match action {
        MeshCommands::Status => client.call("mesh.status", json!({})).await,
        MeshCommands::Peers => client.call("mesh.peers", json!({})).await,
        MeshCommands::Expose {
            port,
            allowed_peers,
            label,
            actor,
            allow_high_risk,
        } => {
            client
                .call(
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
                )
                .await
        }
    }
}

pub(crate) async fn execute_intent_cmd(
    client: &DaemonClient,
    action: IntentCommands,
) -> ResponseEnvelope {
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
        } => {
            client
                .call(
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
                )
                .await
        }
    }
}

pub(crate) async fn execute_sysproxy_cmd(
    client: &DaemonClient,
    action: SysproxyCommands,
) -> ResponseEnvelope {
    match action {
        SysproxyCommands::Status { .. } => client.call("sysproxy.status", json!({})).await,
        SysproxyCommands::Restore { .. } => {
            client
                .call(
                    "sysproxy.restore",
                    json!({
                        "actor_kind": "human",
                        "actor_id": "cli",
                        "reason": "cli sysproxy restore"
                    }),
                )
                .await
        }
    }
}

pub(crate) async fn execute_liquid_cmd(
    client: &DaemonClient,
    action: LiquidCommands,
) -> ResponseEnvelope {
    match action {
        LiquidCommands::Status => client.call("liquid.status", json!({})).await,
        LiquidCommands::Route { target, qos } => {
            client
                .call(
                    "liquid.route",
                    json!({ "target": target, "qos_class": qos }),
                )
                .await
        }
    }
}
