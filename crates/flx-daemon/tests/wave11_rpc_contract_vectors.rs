//! Wave 11A RPC Contract Vector & RSI #06 (L-017) Zero-Trust Deserialize Verification Gate.
//!
//! Verifies `rules.list`, `rules.set` (+ taint rejection), and `rules.test` against
//! `contracts/rpc-contract-vectors.json` and enforces that all Wave 11A authoritative
//! summary/decision structs derive `Serialize` only (never bare `Deserialize`).

use std::path::PathBuf;
use std::time::Duration;

use flx_core::{ControlPlane, Profile};
use flx_daemon::{DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use serde_json::{Value, json};

fn load_contract_vectors() -> Value {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    serde_json::from_str(&raw).expect("valid rpc-contract-vectors.json")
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

#[tokio::test]
async fn wave11a_rules_rpcs_match_authoritative_contract_vectors() {
    let v = load_contract_vectors();
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let rt = DaemonRuntime::new(cp);

    // 1. rules.list
    let list = rpc_json(
        &rt,
        "rules.list",
        v["rpc_methods"]["rules.list"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "rules.list", &list);

    // 2. rules.set (+ AI-actor rejection & UntrustedExternal taint rejection)
    let set_ai = rpc_json(
        &rt,
        "rules.set",
        v["rpc_methods"]["rules.set"]["ai_rejection_params"].clone(),
    )
    .await;
    assert_eq!(
        set_ai["code"],
        v["rpc_methods"]["rules.set"]["ai_expected_code"]
    );

    let set_taint = rpc_json(
        &rt,
        "rules.set",
        v["rpc_methods"]["rules.set"]["taint_rejection_params"].clone(),
    )
    .await;
    assert_eq!(
        set_taint["code"],
        v["rpc_methods"]["rules.set"]["taint_expected_code"]
    );

    let set_ok = rpc_json(
        &rt,
        "rules.set",
        v["rpc_methods"]["rules.set"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "rules.set", &set_ok);

    // 3. rules.test
    let tested = rpc_json(
        &rt,
        "rules.test",
        v["rpc_methods"]["rules.test"]["request_params"].clone(),
    )
    .await;
    assert_envelope_and_keys(&v, "rules.test", &tested);
    assert_eq!(
        tested["facts"]["matched_rule"],
        json!("rule-contract-gemini")
    );
    assert_eq!(tested["facts"]["target_policy"], json!("auto:US"));
}

#[test]
fn wave11a_rsi06_zero_trust_serialize_only_source_guard() {
    let checks: &[(&str, &[&str])] = &[
        (
            "../../crates/flx-core/src/outbound/dialer.rs",
            &[
                "pub enum CryptoSuiteId",
                "pub enum CarrierKind",
                "pub struct TransportPolymorph",
            ],
        ),
        (
            "../../crates/flx-core/src/routing/service_packs.rs",
            &["pub struct ServicePackSummary"],
        ),
        (
            "../../crates/flx-core/src/routing/region.rs",
            &[
                "pub struct RegionGroupSummary",
                "pub struct RegionSelectOutcome",
            ],
        ),
        (
            "../../crates/flx-core/src/routing/process.rs",
            &["pub struct ProcessAncestor", "pub struct ProcessIdentity"],
        ),
        (
            "../../crates/flx-core/src/routing/rules_store.rs",
            &["pub struct UserRuleView"],
        ),
        (
            "../../crates/flx-core/src/config/security.rs",
            &["pub struct OutboundNodeView"],
        ),
    ];

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for (rel_path, types) in checks {
        let src = std::fs::read_to_string(manifest.join(rel_path))
            .unwrap_or_else(|e| panic!("failed reading {rel_path}: {e}"));
        let lines: Vec<&str> = src.lines().collect();
        for ty in *types {
            let idx = lines
                .iter()
                .position(|l| l.contains(ty))
                .unwrap_or_else(|| panic!("missing {ty} in {rel_path}"));
            let window = &lines[idx.saturating_sub(4)..idx];
            assert!(
                !window.iter().any(|l| l.contains("Deserialize")),
                "RSI #06 / L-017 violation: {ty} in {rel_path} must not derive Deserialize"
            );
        }
    }
}
