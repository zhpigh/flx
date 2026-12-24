//! Wave 66A zero-mock live `0600` UDS daemon E2E verification for all 6/6 `sovereign-*`
//! shared crates (`sovereign-config-core`, `sovereign-brain-core`, `sovereign-permissions-core`,
//! `sovereign-feedback-core`, `sovereign-i18n-core`, `sovereign-proto`).

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::feedback::RSI_FEEDBACK_SCHEMA;
use flx_core::permissions::{PERMISSIONS_PROTOCOL, is_allowlisted_deep_link};
use flx_core::{BRAIN_SCHEMA_V1, parse_strict_json_str};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("flx-w66a-{label}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn wave66a_all_six_sovereign_crates_live_uds_e2e() {
    let dir = unique_temp_dir("6crates");
    let sov_root = dir.join("sovereign");
    let handle = start_daemon(DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .expect("start live UDS daemon");

    handle
        .runtime
        .iceberg
        .configure_sovereign_root(sov_root.clone())
        .expect("configure isolated sovereign root");
    handle
        .runtime
        .feedback
        .configure_sovereign_root(sov_root.clone());

    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), None);

    // 1. sovereign-config-core: config.set writes apps/flx/{config.json,audit.jsonl} strictly 0600
    let set_resp = client
        .call(
            "config.set",
            json!({
                "key": "general.theme",
                "value": "dark",
                "reason": "wave66a 0600 check",
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(set_resp.code, ResponseCode::Ok);
    let flx_dir = sov_root.join("apps/flx");
    let cfg_path = flx_dir.join("config.json");
    let audit_path = flx_dir.join("audit.jsonl");
    assert!(cfg_path.is_file() && audit_path.is_file());
    assert!(!sov_root.join("prefs.json").exists());
    for other in ["ori", "emo", "mgo", "sen", "jvs"] {
        assert!(!sov_root.join("apps").join(other).exists());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&flx_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&cfg_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&audit_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // 2. sovereign-brain-core: presets, scan, shared status + existing brain.sync.status compat
    let presets = client.call("brain.presets", json!({})).await;
    assert_eq!(presets.code, ResponseCode::Ok);
    assert_eq!(presets.facts["schema"], BRAIN_SCHEMA_V1);
    assert!(presets.facts["count"].as_u64().unwrap_or(0) >= 6);

    let shared_st = client.call("brain.shared.status", json!({})).await;
    assert_eq!(shared_st.code, ResponseCode::Ok);
    assert_eq!(shared_st.facts["shared_brain"]["schema"], BRAIN_SCHEMA_V1);
    assert_eq!(shared_st.facts["shared_brain"]["privacy_fail_closed"], true);

    let scan = client
        .call("brain.scan", json!({ "probe_timeout_ms": 50 }))
        .await;
    assert_eq!(scan.code, ResponseCode::Ok);
    assert!(scan.facts["report"].is_object());

    let sync_st = client.call("brain.sync.status", json!({})).await;
    assert_eq!(sync_st.code, ResponseCode::Ok);
    assert_eq!(sync_st.facts["sync"]["schema_version"], BRAIN_SCHEMA_V1);

    // 3. sovereign-permissions-core: spec, allowlisted deeplink, fail-closed rejection, cold-launch guard
    let spec = client.call("permissions.spec", json!({})).await;
    assert_eq!(spec.code, ResponseCode::Ok);
    assert_eq!(spec.facts["protocol"], PERMISSIONS_PROTOCOL);
    assert_eq!(spec.facts["count"], 7);

    let dl = client
        .call("permissions.deeplink", json!({ "kind": "accessibility" }))
        .await;
    assert_eq!(dl.code, ResponseCode::Ok);
    assert_eq!(dl.facts["allowlisted"], true);
    let link = dl.facts["deep_link"].as_str().unwrap();
    assert!(is_allowlisted_deep_link(link));

    let bad_dl = client
        .call(
            "permissions.deeplink",
            json!({ "url": "https://evil.example/tcc" }),
        )
        .await;
    assert_eq!(bad_dl.code, ResponseCode::InvalidArgument);

    let cold_eval = client
        .call(
            "permissions.evaluate",
            json!({
                "kind": "notifications",
                "is_cold_launch": true,
                "user_initiated": true,
                "current_state": "not_determined"
            }),
        )
        .await;
    assert_eq!(cold_eval.code, ResponseCode::Ok);
    assert_eq!(
        cold_eval.facts["decision"]["decision"],
        "skip_silent_degrade"
    );
    assert_eq!(cold_eval.facts["decision"]["reason"], "cold_launch_guard");

    // 4. sovereign-feedback-core: consented local-bundle + sovereign.rsi.v1 0600 queue (0 silent upload)
    let fb_submit = client
        .call(
            "feedback.submit",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "user_consented": true,
                "channel": "local-bundle",
                "kind": "friction",
                "summary": "Latency spike with token=secret_abc_999"
            }),
        )
        .await;
    assert_eq!(fb_submit.code, ResponseCode::Ok);
    assert_eq!(fb_submit.facts["rsi_queue_recorded"], true);

    let rsi_q = client.call("feedback.rsi_queue", json!({})).await;
    assert_eq!(rsi_q.code, ResponseCode::Ok);
    assert_eq!(rsi_q.facts["schema"], RSI_FEEDBACK_SCHEMA);
    assert_eq!(rsi_q.facts["count"], 1);
    assert_eq!(rsi_q.facts["entries"][0]["silent_network_upload"], false);
    assert!(!rsi_q.facts.to_string().contains("secret_abc_999"));
    let queue_file = flx_dir.join("feedback-queue.jsonl");
    assert!(queue_file.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&queue_file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // 5. sovereign-i18n-core: shared public dictionary + flx.* isolated overlay
    let i18n_pub = client
        .call(
            "i18n.lookup",
            json!({ "key": "brain.nav.title", "locale": "zh-CN" }),
        )
        .await;
    assert_eq!(i18n_pub.code, ResponseCode::Ok);
    assert_ne!(i18n_pub.facts["value"], "brain.nav.title");
    assert!(i18n_pub.facts["language_options"].as_array().unwrap().len() >= 6);

    let i18n_flx = client
        .call(
            "i18n.lookup",
            json!({ "key": "flx.nav.routing", "locale": "ja" }),
        )
        .await;
    assert_eq!(i18n_flx.code, ResponseCode::Ok);
    assert_eq!(i18n_flx.facts["value"], "経路設定");

    // 6. sovereign-proto: strict JSON rejects Unicode-escaped duplicate keys fail-closed
    assert!(parse_strict_json_str::<Value>(r#"{"ok":true,"\u006fk":false}"#).is_err());

    // Negative control: untrusted_external is blocked from all Wave 66A read endpoints
    let untrusted = client
        .call("permissions.spec", json!({ "trust": "untrusted_external" }))
        .await;
    assert_eq!(untrusted.code, ResponseCode::Unauthorized);

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
