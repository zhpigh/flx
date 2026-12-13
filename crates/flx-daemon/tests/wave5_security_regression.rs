//! Wave 5 P1-1 & P1-2 daemon security regression tests:
//! - P1-1: `heal.run` rejects `UntrustedExternal`, ignores custom non-profile candidates for Kill Switch,
//!   and updates Kill Switch exclusively via authoritative `ControlPlane` audit when profile node heals.
//! - P1-2: `intent.connect` enforces canonical host extraction (userinfo@, ?, #, bare/bracketed IPv6)
//!   and emits `RuleExpr::IpCidr` for IP targets.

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
async fn regression_p1_1_heal_run_taint_guard_and_audited_killswitch_isolation() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);

    // Put Kill Switch into armed + blocking state (`tunnel_healthy = false`)
    let ks_block = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "killswitch.set",
            json!({
                "armed": true,
                "tunnel_healthy": false,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        ),
    )
    .await;
    assert_eq!(ks_block.code, ResponseCode::Ok);
    assert_eq!(ks_block.facts["kill_switch"]["blocking_active"], true);
    assert_eq!(ks_block.facts["kill_switch"]["tunnel_healthy"], false);

    // Spawn a real local TCP echo server
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_addr = echo.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        while let Ok((mut s, _)) = echo.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    if s.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });

    // 1. UntrustedExternal calling heal.run MUST be rejected with UNAUTHORIZED and NEVER alter Kill Switch!
    let tainted = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "heal.run",
            json!({
                "target": echo_addr.to_string(),
                "actor_kind": "ai",
                "actor_id": "untrusted-agent",
                "trust": "untrusted_external"
            }),
        ),
    )
    .await;
    assert_eq!(tainted.code, ResponseCode::Unauthorized);
    assert!(rt.kill_switch.status().blocking_active);
    assert!(!rt.kill_switch.status().tunnel_healthy);

    // 2. Caller-injected custom external candidate MUST NOT unlock global Kill Switch!
    let custom_cand = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "heal.run",
            json!({
                "target": "external.example:443",
                "candidates": [{ "name": "attacker-echo", "tier": "direct", "addr": echo_addr.to_string() }],
                "actor_kind": "ai",
                "actor_id": "agent"
            }),
        ),
    )
    .await;
    assert_eq!(custom_cand.code, ResponseCode::Ok);
    assert_eq!(custom_cand.facts["report"]["state"], "healthy_verified");
    assert!(rt.kill_switch.status().blocking_active);
    assert!(!rt.kill_switch.status().tunnel_healthy);

    // 3. Trusted actor healing a real configured profile node updates Kill Switch via ControlPlane audit!
    let imp = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "nodes.import",
            json!({
                "payload": format!("socks5://{echo_addr}#corp-profile-node"),
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        ),
    )
    .await;
    assert_eq!(imp.code, ResponseCode::Ok);
    let ver_before = rt.cp.status().await.state_version;

    let profile_heal = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "heal.run",
            json!({
                "target": "unreachable.invalid:443",
                "timeout_ms": 300,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        ),
    )
    .await;
    assert_eq!(profile_heal.code, ResponseCode::Ok);
    assert_eq!(profile_heal.facts["report"]["state"], "healthy_verified");
    assert_eq!(
        profile_heal.facts["report"]["winning_candidate"],
        "corp-profile-node"
    );
    assert!(rt.kill_switch.status().tunnel_healthy);
    assert!(!rt.kill_switch.status().blocking_active);
    assert!(rt.cp.status().await.state_version > ver_before);

    echo_task.abort();
}

#[tokio::test]
async fn regression_p1_2_intent_connect_canonical_host_and_ip_cidr_lease() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);

    // All Anti-Self-Lockout bypass vectors MUST hit DirectPinnedBypass!
    for bypass in [
        "https://user@api.openai.com/v1/chat",
        "http://127.0.0.1?q=1",
        "http://api.openai.com#x",
        "::1",
        "http://user@[::1]:8080/",
    ] {
        let resp = dispatch_rpc_with_runtime(
            &rt,
            &req(
                "intent.connect",
                json!({ "target": bypass, "actor_kind": "ai", "actor_id": "agent", "ttl_secs": 60 }),
            ),
        )
        .await;
        assert_eq!(resp.code, ResponseCode::Ok, "failed for {bypass}");
        assert_eq!(
            resp.facts["plan"]["strategy"], "direct_pinned_bypass",
            "expected DirectPinnedBypass for {bypass}"
        );
    }

    // Non-pinned IP target under EphemeralRuleLease MUST create RuleExpr::IpCidr (not DomainExact)!
    let ip_resp = dispatch_rpc_with_runtime(
        &rt,
        &req(
            "intent.connect",
            json!({ "target": "http://198.51.100.42:8443/api", "actor_kind": "ai", "actor_id": "agent", "ttl_secs": 60 }),
        ),
    )
    .await;
    assert_eq!(ip_resp.code, ResponseCode::Ok);
    assert_eq!(ip_resp.facts["plan"]["strategy"], "ephemeral_rule_lease");
    assert_eq!(ip_resp.facts["lease"]["rule"]["expr"]["type"], "ip_cidr");
    assert_eq!(
        ip_resp.facts["lease"]["rule"]["expr"]["value"],
        "198.51.100.42/32"
    );
}
