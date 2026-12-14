use std::time::Duration;

use flx_core::{ControlPlane, Profile};
use flx_daemon::{DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn req(method: &str, params: Value) -> RpcRequest {
    RpcRequest {
        jsonrpc: "2.0".to_string(),
        id: json!(1),
        method: method.to_string(),
        params,
        token: None,
        locale: Some("en".to_string()),
    }
}

#[tokio::test]
async fn daemon_wave5_heal_mesh_acl_taint_intent_and_legacy_import_e2e() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);

    // 1. Legacy weak-crypto import surfaces explicit LegacyWeakCryptoWarning in facts & diagnostic
    let imp = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "nodes.import",
            json!({
                "payload": "[PPTP]\nname = Legacy-Office\nserver = pptp.corp.example\npassword = old",
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        ),
    )
    .await;
    assert_eq!(imp.code, ResponseCode::Ok);
    assert_eq!(
        imp.facts["legacy_warnings"][0]["code"],
        "LegacyWeakCryptoWarning"
    );
    assert!(
        imp.diagnostic
            .as_deref()
            .unwrap_or("")
            .contains("LegacyWeakCryptoWarning")
    );

    // 2. mesh.status reports sovereign identity + PendingVerify (never fake green)
    let ms = dispatch_rpc_with_runtime(&rt, &req("mesh.status", json!({}))).await;
    assert_eq!(ms.code, ResponseCode::Ok);
    assert!(
        ms.facts["mesh"]["local_node_id"]
            .as_str()
            .unwrap()
            .starts_with("flx://peer/")
    );
    assert_eq!(ms.facts["mesh"]["overall_truth"], "pending_verify");

    // 3. mesh.expose rejects high-risk port :17320 by default and rejects UntrustedExternal taint!
    let deny_17320 = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "mesh.expose",
            json!({
                "port": 17320,
                "label": "admin",
                "actor_kind": "ai",
                "actor_id": "agent"
            }),
        ),
    )
    .await;
    assert_eq!(deny_17320.code, ResponseCode::Unauthorized);

    // AI cannot override high-risk denial even with allow_high_risk=true
    let deny_ai_override = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "mesh.expose",
            json!({
                "port": 17320,
                "allow_high_risk": true,
                "actor_kind": "ai",
                "actor_id": "agent"
            }),
        ),
    )
    .await;
    assert_eq!(deny_ai_override.code, ResponseCode::Unauthorized);

    // UntrustedExternal cannot expose ANY port (even safe :17322)
    let deny_taint = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "mesh.expose",
            json!({
                "port": 17322,
                "actor_kind": "human",
                "actor_id": "owner",
                "trust": "untrusted_external"
            }),
        ),
    )
    .await;
    assert_eq!(deny_taint.code, ResponseCode::Unauthorized);

    // Fail-closed malformed trust type must return InvalidArgument (L-010)
    let bad_trust = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "mesh.expose",
            json!({
                "port": 17322,
                "trust": 12345
            }),
        ),
    )
    .await;
    assert_eq!(bad_trust.code, ResponseCode::InvalidArgument);

    // Trusted caller exposing :17322 succeeds & records authoritative audit entry
    let ok_expose = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "mesh.expose",
            json!({
                "port": 17322,
                "allowed_peers": ["flx://peer/aaaa"],
                "label": "mgo-auth",
                "actor_kind": "human",
                "actor_id": "owner",
                "client_plane": "mgo"
            }),
        ),
    )
    .await;
    assert_eq!(ok_expose.code, ResponseCode::Ok);
    assert_eq!(ok_expose.facts["exposed"]["port"], 17322);

    // 4. heal.run against real local loopback echo server verifies bidirectional data -> HealthyVerified
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_addr = echo.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = echo.accept().await {
            let mut buf = [0u8; 8192];
            while let Ok(n) = s.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let _ = s.write_all(&buf[..n]).await;
            }
        }
    });

    let healed = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "heal.run",
            json!({
                "target": echo_addr.to_string(),
                "timeout_ms": 500
            }),
        ),
    )
    .await;
    assert_eq!(healed.code, ResponseCode::Ok);
    assert_eq!(healed.facts["report"]["state"], "healthy_verified");
    assert_eq!(healed.facts["report"]["verified_bidirectional_bytes"], 4096);
    echo_task.abort();

    // 5. intent.connect: pinned LLM API -> DirectPinnedBypass; UntrustedExternal TTL>300 -> Unauthorized;
    // valid region intent -> spawns isolated local proxy with TTL
    let pinned_intent = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "intent.connect",
            json!({
                "target": "https://api.openai.com/v1/models",
                "actor_kind": "ai",
                "actor_id": "agent",
                "ttl_secs": 60
            }),
        ),
    )
    .await;
    assert_eq!(pinned_intent.code, ResponseCode::Ok);
    assert_eq!(
        pinned_intent.facts["plan"]["strategy"],
        "direct_pinned_bypass"
    );

    let tainted_intent = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "intent.connect",
            json!({
                "target": "media.ori.example:443",
                "ttl_secs": 600,
                "actor_kind": "ai",
                "actor_id": "agent",
                "client_plane": "ori",
                "trust": "untrusted_external"
            }),
        ),
    )
    .await;
    assert_eq!(tainted_intent.code, ResponseCode::Unauthorized);

    let ok_intent = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "intent.connect",
            json!({
                "target": "media.ori.example:443",
                "preferred_region": "direct",
                "ttl_secs": 90,
                "actor_kind": "ai",
                "actor_id": "agent",
                "client_plane": "ori",
                "qos_class": "realtime_av",
                "trust": "untrusted_external"
            }),
        ),
    )
    .await;
    assert_eq!(ok_intent.code, ResponseCode::Ok);
    assert_eq!(ok_intent.facts["plan"]["strategy"], "isolated_local_proxy");
    assert_eq!(ok_intent.facts["plan"]["medium"], "quic_datagram");
    assert!(
        ok_intent.facts["isolated_proxy"]["listen_addr"]
            .as_str()
            .unwrap()
            .starts_with("127.0.0.1:")
    );

    let _ = rt.cp.shutdown_isolated_proxies().await;
}
