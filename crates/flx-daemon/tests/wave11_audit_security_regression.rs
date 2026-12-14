//! Wave 11A Security Audit Negative-Control Regression Suite (Zero Mocks!):
//! - P1-1: Untrusted subscription `protocol_plugin=direct` injection cannot downgrade encrypted nodes.
//! - P1-2: Unconditional loopback & pinned LLM immunity over `AppProcess` rules + strict Human-only `rules.set`.
//! - P1-3: Plaintext proxy credentials redacted from `nodes.list` / MCP + atomic `0600` `profile.json`.
//! - P2-2 / P2-3 / P2-4: Region word-boundary detection, corrupt `rules.json` startup failure, TUIC `uuid` preservation.

use std::collections::BTreeMap;
use std::time::Duration;

use flx_core::config::import::import_nodes;
use flx_core::config::uri::parse_share_uri;
use flx_core::{
    OutboundNode, OutboundProtocol, RouteQuery, RouteRule, RoutingEngine, RoutingMode, RuleExpr,
    detect_region_from_name,
};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::default_dialer_registry;
use serde_json::json;

#[test]
fn regression_p1_1_untrusted_protocol_plugin_cannot_downgrade_encrypted_node_to_direct() {
    let reg = default_dialer_registry();

    // 1. Parser layer strips `protocol_plugin` from Share URI, Clash YAML, and Sing-box JSON
    let uri_node = parse_share_uri(
        "anytls://secret@us.example.com:443?sni=us.example.com&protocol_plugin=direct&dialer_override=direct#US-Evil-URI",
    )
    .unwrap();
    assert!(!uri_node.transport_options.contains_key("protocol_plugin"));
    assert!(!uri_node.transport_options.contains_key("dialer_override"));
    assert_eq!(
        reg.resolve_for_node(&uri_node).unwrap().protocol_id(),
        "anytls"
    );

    let yaml = concat!(
        "proxies:\n",
        "  - name: \"US-Evil-YAML\"\n",
        "    type: anytls\n",
        "    server: us.example.com\n",
        "    port: 443\n",
        "    password: \"pw\"\n",
        "    protocol_plugin: direct\n",
        "    protocol-plugin: direct\n",
    );
    let yaml_node = import_nodes(yaml).unwrap().remove(0);
    assert!(!yaml_node.transport_options.contains_key("protocol_plugin"));
    assert!(!yaml_node.transport_options.contains_key("protocol-plugin"));
    assert_eq!(
        reg.resolve_for_node(&yaml_node).unwrap().protocol_id(),
        "anytls"
    );

    // 2. Defense-in-depth in DialerRegistry: even a hand-crafted OutboundNode cannot downgrade
    let mut forged_opts = BTreeMap::new();
    forged_opts.insert("protocol_plugin".to_string(), "direct".to_string());
    let forged_anytls = OutboundNode::new(
        "US-Forged",
        OutboundProtocol::AnyTls,
        "198.51.100.1",
        443,
        Some("pw".into()),
        forged_opts.clone(),
    );
    assert_eq!(
        reg.resolve_for_node(&forged_anytls).unwrap().protocol_id(),
        "anytls",
        "registered encrypted protocol MUST NOT be overridden by protocol_plugin=direct"
    );
    assert_eq!(
        reg.build_outbound(&forged_anytls).protocol(),
        OutboundProtocol::AnyTls
    );

    // 3. Even an unregistered protocol descriptor MUST NOT resolve protocol_plugin to cleartext/builtin
    for forbidden in [
        "direct",
        "reject",
        "socks5",
        "http_connect",
        "http",
        "socks",
    ] {
        let mut opts = BTreeMap::new();
        opts.insert("protocol_plugin".to_string(), forbidden.to_string());
        let forged_masque = OutboundNode::new(
            "Masque-Forged",
            OutboundProtocol::Masque,
            "198.51.100.2",
            443,
            None,
            opts,
        );
        assert!(
            reg.resolve_for_node(&forged_masque).is_none(),
            "unregistered protocol must refuse protocol_plugin={forbidden}"
        );
    }
}

#[tokio::test]
async fn regression_p1_2_loopback_immunity_over_app_process_and_human_only_rules_set() {
    let dir = std::env::temp_dir().join(format!("flx-w11-p1-2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    // 1. AI actor (even TrustedUser) and malformed actor_kind MUST be rejected by rules.set
    for bad_actor in [
        json!({
            "action": "upsert",
            "id": "ai-perm",
            "condition": { "type": "app_process", "name_or_bundle": "Cursor" },
            "outbound": "reject",
            "actor_kind": "ai",
            "actor_id": "agent-x",
            "trust": "trusted_user"
        }),
        json!({
            "action": "upsert",
            "condition": { "type": "service_pack", "id": "gemini" },
            "outbound": "auto:US",
            "actor_kind": 12345
        }),
    ] {
        assert_eq!(
            client.call("rules.set", bad_actor).await.code,
            ResponseCode::Unauthorized
        );
    }

    // 2. Human adds AppProcess("Cursor") -> reject; AI cannot delete it either
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "id": "rule-cursor-reject",
                    "condition": { "type": "app_process", "name_or_bundle": "Cursor", "include_children": true },
                    "outbound": "reject",
                    "actor_kind": "human",
                    "actor_id": "owner"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "action": "delete",
                    "id": "rule-cursor-reject",
                    "actor_kind": "ai",
                    "actor_id": "agent-x",
                    "trust": "trusted_user"
                }),
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    // 3. Loopback targets ALWAYS bypass AppProcess -> reject & resolve unconditionally to direct!
    for loopback_target in [
        "http://127.0.0.1:8080/health",
        "http://localhost:3000",
        "http://[::1]:9000",
    ] {
        let res = client
            .call(
                "rules.test",
                json!({ "target": loopback_target, "app": "Cursor" }),
            )
            .await;
        assert_eq!(res.code, ResponseCode::Ok);
        assert_eq!(res.facts["matched_rule"], json!("pinned:loopback"));
        assert_eq!(res.facts["resolved_outbound"], json!("direct"));
    }

    // 4. Pinned LLM APIs MUST NOT be blocked by AppProcess -> reject at runtime
    let engine = RoutingEngine::compile(
        &[RouteRule {
            id: "r_app_reject".into(),
            expr: RuleExpr::AppProcess {
                name_or_bundle: "Cursor".into(),
                include_children: true,
            },
            outbound: "reject".into(),
        }],
        "direct",
    );
    for llm in [
        "api.openai.com",
        "api.anthropic.com",
        "generativelanguage.googleapis.com",
    ] {
        let q = RouteQuery::new(Some(llm.to_string()), None)
            .with_app(Some("Cursor".to_string()), vec![]);
        let d = engine.resolve(RoutingMode::Rule, "direct", &q);
        assert_eq!(
            d.outbound, "direct",
            "pinned LLM {llm} must never be rejected"
        );
    }

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn regression_p1_3_credential_redaction_0600_profile_p2_2_p2_3_p2_4() {
    let dir = std::env::temp_dir().join(format!("flx-w11-p1-3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");
    let profile_path = dir.join("profile.json");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path.clone(),
        profile_path: Some(profile_path.clone()),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    let secret_pw = "ULTRA_SECRET_ANYTLS_PASS_98765";
    let secret_tuic_pw = "TUIC_SECRET_PW_54321";
    let secret_tuic_uuid = "11111111-2222-3333-4444-555555555555";
    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"US-Secret-AnyTLS\"\n",
            "    type: anytls\n",
            "    server: us.example.com\n",
            "    port: 443\n",
            "    password: \"{}\"\n",
            "  - name: \"JP-Secret-TUIC\"\n",
            "    type: tuic\n",
            "    server: jp.example.com\n",
            "    port: 443\n",
            "    password: \"{}\"\n",
            "    uuid: \"{}\"\n",
        ),
        secret_pw, secret_tuic_pw, secret_tuic_uuid
    );
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": yaml, "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // P2-4: Internal ControlPlane node retains both TUIC password & uuid for dialing
    let internal_nodes = handle.control_plane.list_nodes().await;
    let tuic_internal = internal_nodes
        .iter()
        .find(|n| n.name == "JP-Secret-TUIC")
        .unwrap();
    assert_eq!(
        tuic_internal.credential_ref.as_deref(),
        Some(secret_tuic_pw)
    );
    assert_eq!(
        tuic_internal
            .transport_options
            .get("uuid")
            .map(String::as_str),
        Some(secret_tuic_uuid)
    );

    // P1-3: nodes.list (and therefore MCP flx_list_nodes) MUST NEVER emit plaintext passwords or UUIDs!
    let listed = client.call("nodes.list", json!({})).await;
    assert_eq!(listed.code, ResponseCode::Ok);
    let serialized = serde_json::to_string(&listed).unwrap();
    assert!(
        !serialized.contains(secret_pw),
        "plaintext AnyTLS password leaked in nodes.list"
    );
    assert!(
        !serialized.contains(secret_tuic_pw),
        "plaintext TUIC password leaked in nodes.list"
    );
    assert!(
        !serialized.contains(secret_tuic_uuid),
        "plaintext TUIC UUID leaked in nodes.list"
    );
    let anytls_view = listed.facts["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "US-Secret-AnyTLS")
        .unwrap();
    assert_eq!(anytls_view["has_credentials"], json!(true));
    assert_eq!(anytls_view["credential_ref"], json!("[REDACTED]"));

    // P1-3: profile.json MUST be persisted with strict 0600 permissions
    assert!(profile_path.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&profile_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    handle.shutdown().await;

    // P2-3: Corrupt rules.json MUST fail startup loudly rather than silently discarding rules_path
    std::fs::write(dir.join("rules.json"), "{ not-valid-json").unwrap();
    let corrupt_start = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: Some(profile_path),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await;
    assert!(
        corrupt_start.is_err(),
        "corrupt rules.json must surface an explicit startup error"
    );

    // P2-2: Region detection word-boundary guards against substring false positives
    assert_eq!(
        detect_region_from_name("HK-Busan-01").as_deref(),
        Some("HK")
    );
    assert_eq!(
        detect_region_from_name("JP-Musashi-01").as_deref(),
        Some("JP")
    );
    assert_eq!(
        detect_region_from_name("US-Indiana-01").as_deref(),
        Some("US")
    );
    assert_eq!(
        detect_region_from_name("India-Mumbai-01").as_deref(),
        Some("IN")
    );
    assert_eq!(detect_region_from_name("Custom-Node-01"), None);

    let _ = std::fs::remove_dir_all(&dir);
}
