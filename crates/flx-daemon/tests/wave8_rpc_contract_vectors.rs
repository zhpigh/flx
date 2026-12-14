//! L-014 Cross-Repo Authoritative RPC Contract Verification Gate.
//! Loads `contracts/rpc-contract-vectors.json` and verifies 100% byte-level serde parity for
//! every shared enum (`EscalationTier`, `QosClass`, `TrustLevel`, `ClientPlane`,
//! `ShareEgressPolicy`, `LiquidRouteKind`, `LiquidMedium`, `EgressTruth`) and every live
//! RPC method (`liquid.*`, `pair.*`, `heal.run`, `mesh.*`, `isolated_proxy.*`, `intent.connect`).
//! Any schema or wire-name drift fails `just check` immediately.

use std::fmt::Debug;
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{ClientPlane, ControlPlane, Profile, QosClass, TrustLevel};
use flx_daemon::{DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_heal::EscalationTier;
use flx_mesh::{EgressTruth, LiquidMedium, LiquidRouteKind, ShareEgressPolicy};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn load_contract_vectors() -> Value {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    serde_json::from_str(&raw).expect("valid rpc-contract-vectors.json")
}

fn assert_enum_wire_parity<T>(vectors: &Value, enum_name: &str, all_variants: &[T])
where
    T: Serialize + DeserializeOwned + PartialEq + Debug + Copy,
{
    let expected: Vec<&str> = vectors["enums"][enum_name]["canonical_wire"]
        .as_array()
        .unwrap_or_else(|| panic!("missing enums.{enum_name}.canonical_wire"))
        .iter()
        .map(|v| v.as_str().expect("wire token string"))
        .collect();

    assert_eq!(
        all_variants.len(),
        expected.len(),
        "{enum_name} variant count drift vs contracts/rpc-contract-vectors.json"
    );

    for (variant, expected_wire) in all_variants.iter().zip(expected.iter()) {
        let serialized_bytes = serde_json::to_string(variant).unwrap();
        let expected_bytes = serde_json::to_string(expected_wire).unwrap();
        assert_eq!(
            serialized_bytes, expected_bytes,
            "{enum_name}::{variant:?} byte-level wire drift"
        );
        let roundtrip: T = serde_json::from_str(&expected_bytes)
            .unwrap_or_else(|e| panic!("{enum_name} failed to deserialize {expected_bytes}: {e}"));
        assert_eq!(&roundtrip, variant);
    }

    if let Some(aliases) = vectors["enums"][enum_name]["accepted_aliases"].as_object() {
        for (alias, canonical) in aliases {
            let from_alias: T = serde_json::from_value(Value::String(alias.clone()))
                .unwrap_or_else(|e| panic!("{enum_name} alias {alias:?} failed: {e}"));
            let from_canon: T = serde_json::from_value(canonical.clone()).unwrap();
            assert_eq!(from_alias, from_canon);
        }
    }
}

fn assert_envelope_and_keys(vectors: &Value, method: &str, env_json: &Value) {
    for req_field in vectors["envelope_required_fields"].as_array().unwrap() {
        let k = req_field.as_str().unwrap();
        assert!(
            env_json.get(k).is_some(),
            "{method}: missing envelope field '{k}' in {env_json}"
        );
    }
    let spec = &vectors["rpc_methods"][method];
    let expected_code = spec["expected_code"].as_str().unwrap();
    assert_eq!(
        env_json["code"].as_str().unwrap(),
        expected_code,
        "{method}: unexpected response code in {env_json}"
    );
    let facts = &env_json["facts"];
    for fk in spec["required_fact_keys"].as_array().unwrap() {
        let k = fk.as_str().unwrap();
        assert!(
            facts.get(k).is_some(),
            "{method}: missing facts.{k} in {facts}"
        );
    }
    if let Some(nested_map) = spec.get("required_nested_keys").and_then(Value::as_object) {
        for (parent, child_keys) in nested_map {
            let obj = facts
                .get(parent)
                .unwrap_or_else(|| panic!("{method}: missing nested facts.{parent}"));
            for ck in child_keys.as_array().unwrap() {
                let k = ck.as_str().unwrap();
                assert!(
                    obj.get(k).is_some(),
                    "{method}: missing facts.{parent}.{k} in {obj}"
                );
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
    let env = dispatch_rpc_with_runtime(rt, &req).await;
    serde_json::to_value(&env).unwrap()
}

#[test]
fn l014_contract_enums_match_byte_for_byte() {
    let v = load_contract_vectors();
    assert_eq!(v["$schema_version"], "flx-rpc-contract-v1");

    assert_enum_wire_parity(&v, "EscalationTier", &EscalationTier::ALL);
    assert_enum_wire_parity(
        &v,
        "QosClass",
        &[
            QosClass::Signaling,
            QosClass::RealtimeAv,
            QosClass::SpatialSensor,
            QosClass::ControlTunnel,
            QosClass::DatabaseLongLived,
            QosClass::ObjectStream,
            QosClass::Bulk,
        ],
    );
    for (alias, canon) in v["enums"]["QosClass"]["accepted_parse_aliases"]
        .as_object()
        .unwrap()
    {
        let parsed = QosClass::parse(alias).expect("parse QosClass alias");
        assert_eq!(
            serde_json::to_value(parsed).unwrap(),
            *canon,
            "QosClass::parse({alias}) drift"
        );
    }
    assert_enum_wire_parity(
        &v,
        "TrustLevel",
        &[TrustLevel::TrustedUser, TrustLevel::UntrustedExternal],
    );
    assert_enum_wire_parity(
        &v,
        "ClientPlane",
        &[
            ClientPlane::Ori,
            ClientPlane::Emo,
            ClientPlane::Flx,
            ClientPlane::Mgo,
            ClientPlane::Sen,
            ClientPlane::User,
        ],
    );
    assert_enum_wire_parity(&v, "ShareEgressPolicy", &ShareEgressPolicy::ALL);
    assert_enum_wire_parity(&v, "LiquidRouteKind", &LiquidRouteKind::ALL);
    assert_enum_wire_parity(&v, "LiquidMedium", &LiquidMedium::ALL);
    assert_enum_wire_parity(&v, "EgressTruth", &EgressTruth::ALL);
}

#[tokio::test]
async fn l014_contract_live_rpc_methods_match_wire_vectors() {
    let v = load_contract_vectors();
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);

    // Real local loopback echo server for `heal.run` contract verification
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_addr = echo.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = echo.accept().await {
            let mut buf = [0u8; 4096];
            while let Ok(n) = s.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let _ = s.write_all(&buf[..n]).await;
            }
        }
    });

    // 1. liquid.status, liquid.route, liquid.policy (+ taint rejection)
    let st = rpc_json(
        &rt,
        "liquid.status",
        v["rpc_methods"]["liquid.status"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "liquid.status", &st);

    let route = rpc_json(
        &rt,
        "liquid.route",
        v["rpc_methods"]["liquid.route"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "liquid.route", &route);
    for (k, expected) in v["rpc_methods"]["liquid.route"]["expected_decision_values"]
        .as_object()
        .unwrap()
    {
        assert_eq!(
            route["facts"]["decision"][k], *expected,
            "liquid.route decision.{k}"
        );
    }

    let pol = rpc_json(
        &rt,
        "liquid.policy",
        v["rpc_methods"]["liquid.policy"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "liquid.policy", &pol);
    let pol_taint = rpc_json(
        &rt,
        "liquid.policy",
        v["rpc_methods"]["liquid.policy"]["taint_rejection_params"].clone(),
    )
    .await;
    assert_eq!(
        pol_taint["code"],
        v["rpc_methods"]["liquid.policy"]["taint_expected_code"]
    );

    // 2. pair.create + pair.inspect
    let pair = rpc_json(
        &rt,
        "pair.create",
        v["rpc_methods"]["pair.create"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "pair.create", &pair);
    let uri = pair["facts"]["uri"].as_str().unwrap();
    let insp = rpc_json(&rt, "pair.inspect", json!({ "uri": uri })).await;
    assert_envelope_and_keys(&v, "pair.inspect", &insp);

    // 3. heal.run against real loopback listener
    let mut heal_params = v["rpc_methods"]["heal.run"]["request_params_template"].clone();
    heal_params["target"] = json!(echo_addr.to_string());
    let heal = rpc_json(&rt, "heal.run", heal_params).await;
    assert_envelope_and_keys(&v, "heal.run", &heal);
    for (k, expected) in v["rpc_methods"]["heal.run"]["expected_report_values"]
        .as_object()
        .unwrap()
    {
        assert_eq!(heal["facts"]["report"][k], *expected, "heal.run report.{k}");
    }

    // 4. mesh.status, mesh.peers, mesh.expose
    for method in ["mesh.status", "mesh.peers", "mesh.expose"] {
        let resp = rpc_json(
            &rt,
            method,
            v["rpc_methods"][method]["request_params"].clone(),
        )
        .await;
        assert_envelope_and_keys(&v, method, &resp);
    }

    // 5. isolated_proxy.create -> list -> revoke
    let iso = rpc_json(
        &rt,
        "isolated_proxy.create",
        v["rpc_methods"]["isolated_proxy.create"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "isolated_proxy.create", &iso);
    let proxy_id = iso["facts"]["proxy"]["proxy_id"]
        .as_str()
        .unwrap()
        .to_string();
    let iso_list = rpc_json(&rt, "isolated_proxy.list", json!({})).await;
    assert_envelope_and_keys(&v, "isolated_proxy.list", &iso_list);
    let iso_rev = rpc_json(
        &rt,
        "isolated_proxy.revoke",
        json!({ "proxy_id": proxy_id, "actor_kind": "human", "actor_id": "contract-test" }),
    )
    .await;
    assert_envelope_and_keys(&v, "isolated_proxy.revoke", &iso_rev);

    // 6. intent.connect
    let intent = rpc_json(
        &rt,
        "intent.connect",
        v["rpc_methods"]["intent.connect"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "intent.connect", &intent);

    let _ = rt.cp.shutdown_isolated_proxies().await;
    echo_task.abort();
}
