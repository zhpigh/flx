//! Wave 18A-Core firewall/geosite live UDS RPCs, Human-only & L-010 taint guards,
//! `contracts/rpc-contract-vectors.json` parity, and RSI #06 `Serialize`-only source guards.

use std::path::PathBuf;
use std::time::Duration;

use flx_core::{SubShareMode, SubShareRequestState};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_heal::{FirewallOs, FirewallStatus};
use flx_i18n::ResponseCode;
use flx_mesh::PeerLifecycleState;
use serde_json::{Value, json};

fn load_vectors() -> Value {
    let p =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn assert_fact_keys(vectors: &Value, method: &str, facts: &Value) {
    let spec = &vectors["rpc_methods"][method];
    for k in spec["required_fact_keys"].as_array().unwrap() {
        let key = k.as_str().unwrap();
        assert!(
            facts.get(key).is_some(),
            "{method}: missing facts.{key} in {facts}"
        );
    }
    if let Some(nested) = spec.get("required_nested_keys").and_then(Value::as_object) {
        for (parent, keys) in nested {
            let obj = facts
                .get(parent)
                .unwrap_or_else(|| panic!("{method}: missing facts.{parent}"));
            for ck in keys.as_array().unwrap() {
                let k = ck.as_str().unwrap();
                assert!(
                    obj.get(k).is_some(),
                    "{method}: missing facts.{parent}.{k} in {obj}"
                );
            }
        }
    }
}

#[tokio::test]
async fn wave18a_firewall_geosite_and_human_only_taint_guards_e2e() {
    let v = load_vectors();
    let dir = std::env::temp_dir().join(format!("flx-w18a-guard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client_en = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    let client_zh = DaemonClient::new(&sock, handle.token.clone(), Some("zh-Hans".to_string()));

    // 1. Firewall diagnose + recheck (read-only, localized en & zh-Hans, all 6 OSes)
    let fw = client_en
        .call(
            "firewall.diagnose",
            v["rpc_methods"]["firewall.diagnose"]["request_params"].clone(),
        )
        .await;
    assert_eq!(fw.code, ResponseCode::Ok);
    assert_fact_keys(&v, "firewall.diagnose", &fw.facts);
    assert_eq!(fw.facts["firewall"]["read_only_probe"], json!(true));
    assert_eq!(
        fw.facts["firewall"]["settings_deep_link"],
        json!("x-apple.systempreferences:com.apple.Network-Settings.extension")
    );

    let fwr = client_en
        .call(
            "firewall.recheck",
            v["rpc_methods"]["firewall.recheck"]["request_params"].clone(),
        )
        .await;
    assert_eq!(fwr.code, ResponseCode::Ok);
    assert_fact_keys(&v, "firewall.recheck", &fwr.facts);
    assert_eq!(fwr.facts["firewall"]["recheck_count"], json!(1));

    let fw_zh = client_zh
        .call("firewall.diagnose", json!({ "os": "macos" }))
        .await;
    assert_eq!(fw_zh.code, ResponseCode::Ok);
    assert!(
        fw_zh.facts["firewall"]["summary"]
            .as_str()
            .unwrap()
            .chars()
            .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    );
    assert_eq!(
        client_en
            .call("firewall.diagnose", json!({ "os": "invalid_os" }))
            .await
            .code,
        ResponseCode::InvalidArgument
    );

    // 2. GeoIP/GeoSite status RPC
    let geo = client_en
        .call(
            "rules.geosite_status",
            v["rpc_methods"]["rules.geosite_status"]["request_params"].clone(),
        )
        .await;
    assert_eq!(geo.code, ResponseCode::Ok);
    assert_fact_keys(&v, "rules.geosite_status", &geo.facts);
    assert_eq!(geo.facts["geosite"]["integrity_verified"], json!(true));
    assert_eq!(geo.facts["matched_domain_tag"], json!("CN"));
    assert_eq!(geo.facts["matched_ip_tag"], json!("CN"));

    // 3. Human-only & L-010 UntrustedExternal fail-closed rejections on ALL Wave 18A mutating RPCs
    for method in [
        "pair.regenerate",
        "pair.pending",
        "pair.approve",
        "pair.reject",
        "mesh.disconnect",
        "mesh.reconnect",
        "mesh.forget",
        "mesh.sub_sync_respond",
        "mesh.sub_sync_revoke",
    ] {
        let spec = &v["rpc_methods"][method];
        assert_eq!(
            client_en
                .call(method, spec["ai_rejection_params"].clone())
                .await
                .code,
            ResponseCode::Unauthorized,
            "{method} must reject AI actor"
        );
        assert_eq!(
            client_en
                .call(method, spec["taint_rejection_params"].clone())
                .await
                .code,
            ResponseCode::Unauthorized,
            "{method} must reject UntrustedExternal"
        );
    }
    for method in ["pair.request", "mesh.sub_sync_request"] {
        let spec = &v["rpc_methods"][method];
        assert_eq!(
            client_en
                .call(method, spec["taint_rejection_params"].clone())
                .await
                .code,
            ResponseCode::Unauthorized,
            "{method} must reject UntrustedExternal"
        );
    }

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wave18a_contract_enums_and_rsi06_serialize_only_source_guards() {
    let v = load_vectors();
    let check_enum = |name: &str, actual: Vec<&str>| {
        let expected: Vec<&str> = v["enums"][name]["canonical_wire"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap())
            .collect();
        assert_eq!(actual, expected, "{name} wire enum drift");
    };
    check_enum(
        "PeerLifecycleState",
        PeerLifecycleState::ALL.iter().map(|x| x.as_str()).collect(),
    );
    check_enum(
        "SubShareMode",
        SubShareMode::ALL.iter().map(|x| x.as_str()).collect(),
    );
    check_enum(
        "SubShareRequestState",
        SubShareRequestState::ALL
            .iter()
            .map(|x| x.as_str())
            .collect(),
    );
    check_enum(
        "FirewallOs",
        FirewallOs::ALL.iter().map(|x| x.as_str()).collect(),
    );
    check_enum(
        "FirewallStatus",
        FirewallStatus::ALL.iter().map(|x| x.as_str()).collect(),
    );

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let checks: &[(&str, &[&str])] = &[
        (
            "../../crates/flx-mesh/src/sovereign/types.rs",
            &[
                "pub struct PermanentPairingView",
                "pub struct PendingPairRequestView",
                "pub struct TrustedPeerView",
            ],
        ),
        (
            "../../crates/flx-core/src/sub_share/types.rs",
            &[
                "pub struct SubSummaryView",
                "pub struct SharedNodeDeliverable",
                "pub struct SubShareRequestView",
                "pub struct SubShareGrantView",
                "pub struct SubShareDeliveryView",
                "pub struct SubShareRevokeOutcome",
            ],
        ),
        (
            "../../crates/flx-core/src/routing/geosite.rs",
            &["pub enum GeoPackSource", "pub struct GeoPackStatusView"],
        ),
        (
            "../../crates/flx-heal/src/firewall.rs",
            &[
                "pub struct FirewallGuidanceStep",
                "pub struct FirewallDiagnosis",
            ],
        ),
    ];
    for (rel, types) in checks {
        let src = std::fs::read_to_string(manifest.join(rel)).unwrap();
        let lines: Vec<&str> = src.lines().collect();
        for ty in *types {
            let idx = lines
                .iter()
                .position(|l| l.contains(ty))
                .unwrap_or_else(|| panic!("missing {ty} in {rel}"));
            let window = &lines[idx.saturating_sub(4)..idx];
            assert!(
                !window.iter().any(|l| l.contains("Deserialize")),
                "RSI #06 violation: {ty} in {rel} must be Serialize-only"
            );
        }
    }
}
