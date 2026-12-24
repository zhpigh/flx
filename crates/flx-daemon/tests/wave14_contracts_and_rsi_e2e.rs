//! Wave 14A Authoritative RPC Contract Vector, RSI #06 Serialize-Only Guard, and RSI #09 `.bak`
//! Disaster Recovery Verification Suite (`sub.list`, `sub.refresh`, `wifi.guard`).

use std::path::PathBuf;
use std::time::Duration;

use flx_core::{
    ControlPlane, Profile, SubscriptionMeta, SubscriptionUserinfo, UntrustedWifiAction,
    WifiGuardDecisionKind, WifiGuardPolicy, WifiTrustState, load_subscriptions_with_recovery,
    load_wifi_guard_with_recovery, save_subscriptions_atomic, save_wifi_guard_atomic,
};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime, start_daemon,
};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn load_contract_vectors() -> Value {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn assert_contract_envelope(vectors: &Value, method: &str, env_json: &Value) {
    for req_field in vectors["envelope_required_fields"].as_array().unwrap() {
        let k = req_field.as_str().unwrap();
        assert!(env_json.get(k).is_some(), "{method}: missing {k}");
    }
    let spec = &vectors["rpc_methods"][method];
    assert_eq!(
        env_json["code"].as_str().unwrap(),
        spec["expected_code"].as_str().unwrap(),
        "{method}: code mismatch in {env_json}"
    );
    let facts = &env_json["facts"];
    for fk in spec["required_fact_keys"].as_array().unwrap() {
        let k = fk.as_str().unwrap();
        assert!(facts.get(k).is_some(), "{method}: missing facts.{k}");
    }
    if let Some(nested) = spec.get("required_nested_keys").and_then(Value::as_object) {
        for (parent, keys) in nested {
            let obj = facts.get(parent).unwrap();
            for ck in keys.as_array().unwrap() {
                let k = ck.as_str().unwrap();
                assert!(obj.get(k).is_some(), "{method}: missing facts.{parent}.{k}");
            }
        }
    }
}

async fn rpc_json(rt: &DaemonRuntime, method: &str, params: Value) -> Value {
    let req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        id: json!(1),
        method: method.to_string(),
        params,
        token: None,
        locale: Some("en".to_string()),
    };
    serde_json::to_value(dispatch_rpc_with_runtime(rt, &req).await).unwrap()
}

#[tokio::test]
async fn wave14a_rpc_methods_and_enums_match_authoritative_contract_vectors() {
    let v = load_contract_vectors();

    let expected_trust: Vec<Value> = WifiTrustState::ALL
        .iter()
        .map(|x| serde_json::to_value(x).unwrap())
        .collect();
    assert_eq!(
        v["enums"]["WifiTrustState"]["canonical_wire"],
        Value::Array(expected_trust)
    );
    let expected_dec: Vec<Value> = WifiGuardDecisionKind::ALL
        .iter()
        .map(|x| serde_json::to_value(x).unwrap())
        .collect();
    assert_eq!(
        v["enums"]["WifiGuardDecisionKind"]["canonical_wire"],
        Value::Array(expected_dec)
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sub_addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for _ in 0..2 {
            if let Ok((mut s, _)) = listener.accept().await {
                let _ = s.read(&mut [0u8; 512]).await;
                let body =
                    "vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.10:443#ContractNode\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nSubscription-Userinfo: upload=10; download=20; total=100; expire=1900000000\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
            }
        }
    });

    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);
    rt.set_allow_loopback_sub_fetch_for_test(true);

    // Seed via sub.fetch then verify sub.list + sub.refresh + wifi.guard contracts
    let mut fetch_p = v["rpc_methods"]["sub.fetch"]["request_params_template"].clone();
    fetch_p["url"] = json!(format!("http://{sub_addr}/sub?token=HIDDEN_CONTRACT_TOK"));
    let fetched = rpc_json(&rt, "sub.fetch", fetch_p).await;
    assert_contract_envelope(&v, "sub.fetch", &fetched);

    let listed = rpc_json(
        &rt,
        "sub.list",
        v["rpc_methods"]["sub.list"]["request_params"].clone(),
    )
    .await;
    assert_contract_envelope(&v, "sub.list", &listed);

    let ref_spec = &v["rpc_methods"]["sub.refresh"];
    assert_eq!(
        rpc_json(&rt, "sub.refresh", ref_spec["ai_rejection_params"].clone()).await["code"],
        ref_spec["ai_expected_code"]
    );
    assert_eq!(
        rpc_json(
            &rt,
            "sub.refresh",
            ref_spec["taint_rejection_params"].clone()
        )
        .await["code"],
        ref_spec["taint_expected_code"]
    );
    let refreshed = rpc_json(&rt, "sub.refresh", ref_spec["request_params"].clone()).await;
    assert_contract_envelope(&v, "sub.refresh", &refreshed);

    let wg_spec = &v["rpc_methods"]["wifi.guard"];
    assert_eq!(
        rpc_json(&rt, "wifi.guard", wg_spec["ai_rejection_params"].clone()).await["code"],
        wg_spec["ai_expected_code"]
    );
    assert_eq!(
        rpc_json(&rt, "wifi.guard", wg_spec["taint_rejection_params"].clone()).await["code"],
        wg_spec["taint_expected_code"]
    );
    let wg_ok = rpc_json(&rt, "wifi.guard", wg_spec["request_params"].clone()).await;
    assert_contract_envelope(&v, "wifi.guard", &wg_ok);

    server.abort();
}

#[test]
fn wave14a_rsi06_serialize_only_and_rsi09_bak_recovery() {
    // 1. RSI #06 zero-trust Serialize-only static source guard
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for (rel, tys) in [
        (
            "../../crates/flx-core/src/config/subscription.rs",
            &[
                "pub struct SubscriptionUserinfo",
                "pub struct SubscriptionMeta",
                "pub struct SubscriptionMetaView",
            ][..],
        ),
        (
            "../../crates/flx-core/src/routing/wifi_guard.rs",
            &[
                "pub enum WifiTrustState",
                "pub enum WifiGuardDecisionKind",
                "pub struct WifiGuardPolicy",
                "pub struct WifiGuardPolicyView",
                "pub struct WifiGuardEvaluation",
            ][..],
        ),
    ] {
        let src = std::fs::read_to_string(manifest.join(rel)).unwrap();
        let lines: Vec<&str> = src.lines().collect();
        for ty in tys {
            let idx = lines.iter().position(|l| l.contains(ty)).unwrap();
            assert!(
                !lines[idx.saturating_sub(4)..idx]
                    .iter()
                    .any(|l| l.contains("Deserialize")),
                "RSI #06 violation: {ty} in {rel} must not derive Deserialize"
            );
        }
    }

    // 2. RSI #09 .bak disaster recovery for subscriptions.json & wifi-guard.json
    let dir = std::env::temp_dir().join(format!("flx-w14a-rsi09-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let subs_path = dir.join("subscriptions.json");
    let m1 = SubscriptionMeta::new(
        "Group-A",
        "https://sub.example.com/feed?token=TOK1",
        3,
        SubscriptionUserinfo::parse_header("upload=1; download=2; total=10; expire=1900000000"),
        1_700_000_000,
        3600,
    )
    .unwrap();
    save_subscriptions_atomic(&subs_path, std::slice::from_ref(&m1)).unwrap();
    save_subscriptions_atomic(&subs_path, &[m1]).unwrap();
    std::fs::write(&subs_path, b"{corrupted").unwrap();
    let (rec_subs, subs_meta) = load_subscriptions_with_recovery(&subs_path).unwrap();
    assert!(subs_meta.recovered_from_backup);
    assert_eq!(rec_subs.len(), 1);
    assert_eq!(rec_subs[0].group, "Group-A");

    let wg_path = dir.join("wifi-guard.json");
    let mut wg = WifiGuardPolicy::default();
    wg.update_config(
        Some(true),
        Some(vec!["Home-5G".to_string()]),
        Some(UntrustedWifiAction::parse("auto:US").unwrap()),
    );
    save_wifi_guard_atomic(&wg_path, &wg).unwrap();
    save_wifi_guard_atomic(&wg_path, &wg).unwrap();
    std::fs::write(&wg_path, b"{truncated").unwrap();
    let (rec_wg, wg_meta) = load_wifi_guard_with_recovery(&wg_path).unwrap();
    assert!(wg_meta.recovered_from_backup);
    assert!(rec_wg.enabled);
    assert_eq!(rec_wg.trusted_ssids, vec!["Home-5G".to_string()]);
    assert_eq!(rec_wg.untrusted_action.as_wire_str(), "auto:US");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave14a_sensitive_direct_pack_routes_banking_gov_and_lan_direct() {
    let dir = std::env::temp_dir().join(format!("flx-w14a-sens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));

    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": "ss://YWVzLTI1Ni1nY206cHc=@198.51.100.55:8388#US-Proxy-01", "actor_kind": "human" }),
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "US-Proxy-01", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    let listed = client.call("rules.list", json!({})).await;
    let pack = listed.facts["service_packs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "sensitive_direct")
        .expect("sensitive_direct pack present");
    assert_eq!(pack["category"], json!("direct"));
    assert_eq!(pack["recommended_target"], json!("direct"));
    assert!(pack["domain_count"].as_u64().unwrap() >= 25);
    assert!(pack["cidr_count"].as_u64().unwrap() >= 8);

    for target in [
        "https://www.icbc.com.cn/icbc/",
        "https://www.cmbchina.com/personal/",
        "https://www.unionpay.com/",
        "https://www.gov.cn/zhengce/",
        "https://kyfw.12306.cn/otn/",
        "192.168.1.1",
        "10.20.30.40",
        "224.0.0.251",
    ] {
        let res = client.call("rules.test", json!({ "target": target })).await;
        assert_eq!(res.code, ResponseCode::Ok, "target={target}");
        assert_eq!(res.facts["resolved_outbound"], json!("direct"));
        assert_eq!(res.facts["matched_rule"], json!("builtin:sensitive_direct"));
        assert_eq!(
            res.facts["matched_source"],
            json!("builtin_service_pack:sensitive_direct")
        );
    }

    let overseas = client
        .call("rules.test", json!({ "target": "https://example.org/" }))
        .await;
    assert_eq!(overseas.facts["resolved_outbound"], json!("US-Proxy-01"));
    assert_eq!(overseas.facts["matched_source"], json!("default_outbound"));

    let dns = client
        .call("dns.resolve", json!({ "domain": "www.cmbchina.com" }))
        .await;
    assert_eq!(dns.code, ResponseCode::Ok);
    assert_eq!(dns.facts["resolution"]["fake_ip"], json!(false));
    assert_eq!(
        dns.facts["resolution"]["upstream_route"],
        json!("china_direct")
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
