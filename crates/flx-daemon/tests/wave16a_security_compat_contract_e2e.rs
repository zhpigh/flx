//! Wave 16A Security, Legacy Compatibility & RPC Contract Regression Suite (Zero Mocks!):
//! 1. Anti-Self-Lockout cannot be bypassed by `ApiEndpoint`, `ProcessAndTarget`, or `NodePolicy`
//!    (`direct_bypass` / `allow_only` / `ForceGlobal`).
//! 2. Strict Human-only & L-010 `UntrustedExternal` fail-closed guards across ALL new `rules.set` actions.
//! 3. 100% lossless backward-compatible loading of legacy v1 `rules.json` (without `node_policies`) + `0600` mode.
//! 4. Authoritative `contracts/rpc-contract-vectors.json` parity & RSI #06 Serialize-only source guard.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{
    ControlPlane, MatchedLayer, NodePolicy, NodePolicyMode, Profile, RouteQuery, RoutingEngine,
    RoutingMode, UserRuleCondition,
};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime, start_daemon,
};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};

#[tokio::test]
async fn wave16a_anti_self_lockout_and_human_only_taint_guards_cannot_be_bypassed() {
    let dir = std::env::temp_dir().join(format!("flx-w16a-sec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    // 1. Anti-Self-Lockout rejects loopback & rejecting pinned LLM via ApiEndpoint, ProcessAndTarget, and NodePolicy!
    for bad_req in [
        json!({
            "condition": { "type": "api_endpoint", "host": "localhost", "port": 8080, "path_prefix": "/api" },
            "outbound": "auto:US",
            "actor_kind": "human"
        }),
        json!({
            "condition": { "type": "api_endpoint", "host": "127.0.0.1", "port": 3000 },
            "outbound": "reject",
            "actor_kind": "human"
        }),
        json!({
            "condition": { "type": "api_endpoint", "host": "api.openai.com", "port": 443, "path_prefix": "/v1" },
            "outbound": "reject",
            "actor_kind": "human"
        }),
        json!({
            "condition": { "type": "process_and_target", "process": "curl", "target_host": "localhost" },
            "outbound": "auto:US",
            "actor_kind": "human"
        }),
        json!({
            "condition": { "type": "process_and_target", "process": "Cursor", "target_host": "api.anthropic.com" },
            "outbound": "reject",
            "actor_kind": "human"
        }),
        json!({
            "action": "set_node_policy",
            "node_name": "US-Node-01",
            "node_policy": {
                "mode_override": "force_global",
                "direct_bypass": [{ "type": "api_endpoint", "host": "127.0.0.1", "port": 9000 }]
            },
            "actor_kind": "human"
        }),
    ] {
        assert_eq!(
            client.call("rules.set", bad_req).await.code,
            ResponseCode::PinnedByAntiSelfLockout
        );
    }

    // 2. Human-only & L-010 UntrustedExternal fail-closed rejections on ALL new Wave 16A actions!
    for unauthorized in [
        json!({ "action": "toggle", "id": "r1", "enabled": false, "actor_kind": "ai", "actor_id": "a1", "trust": "trusted_user" }),
        json!({ "action": "reorder", "order": ["r1"], "actor_kind": "ai", "actor_id": "a1", "trust": "trusted_user" }),
        json!({ "action": "set_node_policy", "node_name": "JP-1", "mode_override": "force_global", "actor_kind": "ai", "actor_id": "a1", "trust": "trusted_user" }),
        json!({ "action": "delete_node_policy", "node_name": "JP-1", "actor_kind": "ai", "actor_id": "a1", "trust": "trusted_user" }),
        json!({ "action": "set_node_policies", "node_policies": {}, "actor_kind": "human", "actor_id": "ext", "trust": "untrusted_external" }),
        json!({ "action": "set_node_policy", "node_name": "JP-1", "mode_override": "rule_only", "actor_kind": "human", "actor_id": "ext", "trust": "untrusted_external" }),
    ] {
        assert_eq!(
            client.call("rules.set", unauthorized).await.code,
            ResponseCode::Unauthorized
        );
    }

    // 3. Defense-in-depth in RoutingEngine: NodePolicy (ForceGlobal / allow_only / direct_bypass)
    //    NEVER overrides Layer 0 loopback or pinned LLM channels!
    let mut policies = BTreeMap::new();
    policies.insert(
        "JP-Strict".to_string(),
        NodePolicy {
            mode_override: NodePolicyMode::ForceGlobal,
            allow_only: vec![UserRuleCondition::DomainSuffix {
                domain: "only-allowed.example".to_string(),
            }],
            direct_bypass: vec![UserRuleCondition::DomainSuffix {
                domain: "api.openai.com".to_string(),
            }],
        },
    );
    let engine = RoutingEngine::compile_with_policies(&[], &[], &policies, "JP-Strict");

    let d_loop = engine.resolve(
        RoutingMode::Rule,
        "JP-Strict",
        &RouteQuery::new(Some("localhost".into()), None),
    );
    assert_eq!(d_loop.matched_layer, MatchedLayer::AntiSelfLockout);
    assert_eq!(d_loop.outbound, "direct");

    let d_llm = engine.resolve(
        RoutingMode::Rule,
        "JP-Strict",
        &RouteQuery::new(Some("api.openai.com".into()), None),
    );
    assert_eq!(d_llm.matched_layer, MatchedLayer::AntiSelfLockout);
    assert_eq!(d_llm.matched_rule, "pinned:llm_guard");
    assert_eq!(d_llm.outbound, "JP-Strict");

    // Non-pinned domain respects NodePolicy allow_only fallback -> direct
    let d_bg = engine.resolve(
        RoutingMode::Rule,
        "JP-Strict",
        &RouteQuery::new(Some("background.example".into()), None),
    );
    assert_eq!(d_bg.matched_layer, MatchedLayer::NodePolicy);
    assert_eq!(d_bg.outbound, "direct");

    // Mode override RuleOnly overrides Global mode cleanly
    let mut ro_policies = BTreeMap::new();
    ro_policies.insert(
        "US-RuleOnly".to_string(),
        NodePolicy {
            mode_override: NodePolicyMode::RuleOnly,
            allow_only: Vec::new(),
            direct_bypass: Vec::new(),
        },
    );
    let ro_engine = RoutingEngine::compile_with_policies(
        &[],
        &[flx_core::RouteRule {
            id: "builtin:china_direct".into(),
            expr: flx_core::RuleExpr::ServicePack("china_direct".into()),
            outbound: "direct".into(),
        }],
        &ro_policies,
        "US-RuleOnly",
    );
    let d_cn = ro_engine.resolve(
        RoutingMode::Global,
        "US-RuleOnly",
        &RouteQuery::new(Some("www.baidu.com".into()), None),
    );
    assert_eq!(d_cn.outbound, "direct");
    assert_eq!(d_cn.matched_layer, MatchedLayer::GlobalDefault);
    assert_eq!(d_cn.matched_rule, "builtin:china_direct");

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave16a_legacy_v1_rules_json_loads_losslessly_and_persists_0600() {
    let dir = std::env::temp_dir().join(format!("flx-w16a-legacy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Write a genuine Wave 11–15 v1 rules.json (no `node_policies` field at all)
    let legacy_json = json!({
        "version": 1,
        "rules": [
            {
                "id": "legacy-rule-1",
                "enabled": true,
                "condition": { "type": "service_pack", "id": "gemini" },
                "outbound": "auto:US",
                "note": "keep gemini on US"
            },
            {
                "id": "legacy-rule-2",
                "enabled": false,
                "condition": { "type": "domain_suffix", "domain": "corp.example" },
                "outbound": "direct"
            }
        ]
    });
    let rules_path = dir.join("rules.json");
    std::fs::write(
        &rules_path,
        serde_json::to_vec_pretty(&legacy_json).unwrap(),
    )
    .unwrap();

    let sock_path = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    let listed = client.call("rules.list", json!({})).await;
    assert_eq!(listed.code, ResponseCode::Ok);
    assert_eq!(listed.facts["rules"].as_array().unwrap().len(), 2);
    assert_eq!(listed.facts["rules"][0]["id"], json!("legacy-rule-1"));
    assert_eq!(listed.facts["rules"][1]["enabled"], json!(false));
    assert_eq!(listed.facts["node_policies"], json!({}));

    // Mutate and verify strict 0600 permissions on disk
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "action": "toggle",
                    "id": "legacy-rule-2",
                    "enabled": true,
                    "actor_kind": "human"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&rules_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave16a_contract_vectors_and_rsi06_serialize_only_guard() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(manifest.join("../../contracts/rpc-contract-vectors.json"))
            .unwrap(),
    )
    .unwrap();

    // 1. Verify MatchedLayer & NodePolicyMode enum wire parity
    let layers = [
        MatchedLayer::AntiSelfLockout,
        MatchedLayer::NodePolicy,
        MatchedLayer::UserRule,
        MatchedLayer::GlobalDefault,
    ];
    let expected_layers: Vec<&str> = v["enums"]["MatchedLayer"]["canonical_wire"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert_eq!(
        layers.iter().map(|l| l.as_str()).collect::<Vec<_>>(),
        expected_layers
    );

    let modes = [
        NodePolicyMode::FollowGlobal,
        NodePolicyMode::ForceGlobal,
        NodePolicyMode::RuleOnly,
    ];
    let expected_modes: Vec<&str> = v["enums"]["NodePolicyMode"]["canonical_wire"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert_eq!(
        modes.iter().map(|m| m.as_str()).collect::<Vec<_>>(),
        expected_modes
    );

    // 2. Execute live Wave 16A contract vectors
    let rt = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(5),
    ));
    let call = |method: &str, params: Value| {
        let rt = rt.clone();
        let method = method.to_string();
        async move {
            let req = RpcRequest {
                jsonrpc: "2.0".to_string(),
                id: json!(1),
                method,
                params,
                token: None,
                locale: Some("en".to_string()),
            };
            serde_json::to_value(dispatch_rpc_with_runtime(&rt, &req).await).unwrap()
        }
    };

    let ep_resp = call(
        "rules.set",
        v["rpc_methods"]["rules.set"]["api_endpoint_request_params"].clone(),
    )
    .await;
    assert_eq!(ep_resp["code"], json!("OK"));
    let pt_resp = call(
        "rules.set",
        v["rpc_methods"]["rules.set"]["process_and_target_request_params"].clone(),
    )
    .await;
    assert_eq!(pt_resp["code"], json!("OK"));
    let np_resp = call(
        "rules.set",
        v["rpc_methods"]["rules.set"]["node_policy_request_params"].clone(),
    )
    .await;
    assert_eq!(np_resp["code"], json!("OK"));
    for fk in v["rpc_methods"]["rules.set"]["node_policy_required_fact_keys"]
        .as_array()
        .unwrap()
    {
        assert!(np_resp["facts"].get(fk.as_str().unwrap()).is_some());
    }

    // 3. RSI #06 Serialize-only source guard for new Wave 16A wire views
    let checks: &[(&str, &[&str])] = &[
        (
            "../../crates/flx-core/src/routing/node_policy.rs",
            &["pub enum MatchedLayer", "pub struct NodePolicyView"],
        ),
        (
            "../../crates/flx-core/src/routing/rules_store.rs",
            &[
                "pub struct UserRuleConditionView",
                "pub struct UserRuleView",
            ],
        ),
        (
            "../../crates/flx-core/src/routing/mod.rs",
            &["pub struct RouteDecision"],
        ),
    ];
    for (rel_path, types) in checks {
        let src = std::fs::read_to_string(manifest.join(rel_path)).unwrap();
        let lines: Vec<&str> = src.lines().collect();
        for ty in *types {
            let idx = lines.iter().position(|l| l.contains(ty)).unwrap();
            let window = &lines[idx.saturating_sub(4)..idx];
            assert!(
                !window.iter().any(|l| l.contains("Deserialize")),
                "RSI #06 violation: {ty} in {rel_path} must be Serialize-only"
            );
        }
    }
}
