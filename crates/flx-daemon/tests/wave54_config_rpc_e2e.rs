//! Wave 54A zero-mock live UDS daemon E2E regression tests for `sovereign.dual-iceberg.v1`:
//! 1. Physical isolation (`apps/flx/` only; never writes `prefs.json` or sibling apps).
//! 2. Schema completeness, bilingual search, `deny_unknown`, and untrusted taint / actor spoofing guards.
//! 3. Tier 1 Instant (`< 16ms`) mode switch, overrides, and reset.
//! 4. Tier 2 Rebind (`mixed_port`) with real TCP port conflict fail-closed auto-rollback + live swap.
//! 5. Tier 3 WorkerDrain (`tun_enabled`) graceful switch & privilege-safe fallback.
//! 6. Tier 4 15s Dead-Man's Switch (`exit_outbound`) auto-rollback on timeout & confirm persistence.
//! 7. R2/R3 AI self-confirm hard rejection, one-shot token burn, and `audit.jsonl` Human/AI/System attribution.

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "flx-w54-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn free_loopback_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

async fn spawn_isolated_daemon(
    mixed_port: Option<u16>,
) -> (DaemonHandle, DaemonClient, PathBuf, PathBuf) {
    let dir = unique_tmp_dir("daemon");
    let sov_root = dir.join("sovereign");
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(15),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: mixed_port.map(|p| SocketAddr::from(([127, 0, 0, 1], p))),
    })
    .await
    .unwrap();
    handle
        .runtime
        .iceberg
        .configure_sovereign_root(sov_root.clone())
        .expect("configure isolated sovereign root");
    let token = std::fs::read_to_string(&tok_file)
        .unwrap()
        .trim()
        .to_string();
    let client = DaemonClient::new(sock.to_str().unwrap(), token, Some("en".into()));
    (handle, client, dir, sov_root)
}

async fn issue_human_token(client: &DaemonClient, key: &str, value: Value, risk: &str) -> String {
    let prev = client
        .call("config.preview", json!({ "key": key, "value": value }))
        .await;
    assert_eq!(prev.code, ResponseCode::Ok, "{prev:?}");
    let ops_hash = prev.facts["preview"]["ops_hash"].as_str().unwrap();
    let tok_env = client
        .call(
            "config.issue_token",
            json!({
                "ops_hash": ops_hash,
                "risk": risk,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(tok_env.code, ResponseCode::Ok, "{tok_env:?}");
    tok_env.facts["confirm_token"]["token"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn wave54_isolation_schema_guards_and_r2_r3_ai_rejection() {
    let (handle, client, dir, sov_root) = spawn_isolated_daemon(None).await;

    // 1. Schema completeness & bilingual search.
    let sch = client
        .call("config.schema", json!({ "query": "端口", "limit": 3 }))
        .await;
    assert_eq!(sch.code, ResponseCode::Ok);
    assert_eq!(sch.facts["app_id"], "flx");
    assert_eq!(sch.facts["total_specs"], 20);
    assert_eq!(sch.facts["l1_count"], 4);
    assert_eq!(sch.facts["l3_count"], 16);
    assert_eq!(sch.facts["search_hits"][0]["key"], "inbound.mixed_port");

    // 2. Strict deny_unknown, untrusted taint guard, and actor_kind spoofing rejection.
    let unk = client
        .call("config.get", json!({ "key": "mode", "injected": 1 }))
        .await;
    assert_eq!(unk.code, ResponseCode::InvalidArgument);
    let taint_r = client
        .call("config.get", json!({ "trust": "untrusted_external" }))
        .await;
    assert_eq!(taint_r.code, ResponseCode::Unauthorized);
    let taint_w = client
        .call(
            "config.set",
            json!({ "key": "mode", "value": "global", "trust": "untrusted_external" }),
        )
        .await;
    assert_eq!(taint_w.code, ResponseCode::Unauthorized);
    let spoof = client
        .call(
            "config.set",
            json!({ "key": "mode", "value": "global", "actor_kind": "system" }),
        )
        .await;
    assert_eq!(spoof.code, ResponseCode::InvalidArgument);

    // 3. Tier 1 Instant (< 16ms) mode switch + physical isolation under apps/flx/ only.
    let t0 = Instant::now();
    let set_mode = client
        .call(
            "config.set",
            json!({
                "key": "mode",
                "value": "global",
                "reason": "human switch",
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(set_mode.code, ResponseCode::Ok);
    assert!(elapsed_ms < 250.0);
    assert!(set_mode.facts["receipt"]["latency_ms"].as_f64().unwrap() < 16.0);
    assert_eq!(handle.control_plane.status().await.mode.as_str(), "global");

    let ov = client.call("config.overrides", json!({})).await;
    assert_eq!(ov.code, ResponseCode::Ok);
    assert_eq!(ov.facts["count"], 1);
    assert_eq!(ov.facts["overrides"]["routing.mode"]["value"], "global");

    assert!(sov_root.join("apps/flx/config.json").is_file());
    assert!(sov_root.join("apps/flx/audit.jsonl").is_file());
    assert!(!sov_root.join("prefs.json").exists());
    for sibling in ["ori", "emo", "mgo", "sen", "jvs"] {
        assert!(!sov_root.join("apps").join(sibling).exists());
    }

    // 4. AI R1 succeeds with 5s undo_toast; AI R2/R3 self-confirm is HARD-REJECTED!
    let ai_r1 = client
        .call(
            "config.set",
            json!({
                "key": "fake_ip",
                "value": false,
                "reason": "ai diag",
                "actor_kind": "ai",
                "actor_id": "mcp-agent"
            }),
        )
        .await;
    assert_eq!(ai_r1.code, ResponseCode::Ok);
    assert!(ai_r1.facts["receipt"]["undo_toast"]["tx_id"].is_string());

    let ai_r2_self = client
        .call(
            "config.set",
            json!({
                "key": "strict_hold",
                "value": false,
                "confirm": true,
                "actor_kind": "ai",
                "actor_id": "mcp-agent"
            }),
        )
        .await;
    assert_eq!(ai_r2_self.code, ResponseCode::Unauthorized);
    assert_eq!(ai_r2_self.facts["error_code"], "REMOTE_CONFIRM_FORBIDDEN");

    let ai_r3_force = client
        .call(
            "config.set",
            json!({
                "key": "kill_switch",
                "value": false,
                "force": true,
                "actor_kind": "ai",
                "actor_id": "mcp-agent"
            }),
        )
        .await;
    assert_eq!(ai_r3_force.code, ResponseCode::Unauthorized);
    assert_eq!(ai_r3_force.facts["error_code"], "REMOTE_CONFIRM_FORBIDDEN");

    // AI cannot mint local confirm tokens.
    let ai_tok = client
        .call(
            "config.issue_token",
            json!({
                "ops_hash": "deadbeef",
                "risk": "R3",
                "actor_kind": "ai",
                "actor_id": "mcp-agent"
            }),
        )
        .await;
    assert_eq!(ai_tok.code, ResponseCode::Unauthorized);

    // Human local R3 one-shot token succeeds once and burns on replay.
    let r3_tok = issue_human_token(&client, "kill_switch", json!(false), "R3").await;
    let r3_ok = client
        .call(
            "config.set",
            json!({
                "key": "kill_switch",
                "value": false,
                "confirm_token": r3_tok,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(r3_ok.code, ResponseCode::Ok);
    assert!(!handle.control_plane.status().await.kill_switch);
    assert!(!handle.runtime.kill_switch.status().armed);

    let r3_replay = client
        .call(
            "config.set",
            json!({
                "key": "kill_switch",
                "value": false,
                "confirm_token": r3_tok,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(r3_replay.code, ResponseCode::Unauthorized);
    assert_eq!(r3_replay.facts["error_code"], "INVALID_CONFIRM_TOKEN");

    // 5. audit.jsonl distinguishes human vs ai entries cleanly.
    let audit_human = client
        .call("config.audit", json!({ "actor_kind": "human" }))
        .await;
    let audit_ai = client
        .call("config.audit", json!({ "actor_kind": "ai" }))
        .await;
    assert!(audit_human.facts["count"].as_u64().unwrap() >= 2);
    assert!(audit_ai.facts["count"].as_u64().unwrap() >= 3);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

async fn set_with_token(
    client: &DaemonClient,
    key: &str,
    value: Value,
    risk: &str,
) -> flx_i18n::ResponseEnvelope {
    let tok = issue_human_token(client, key, value.clone(), risk).await;
    client
        .call(
            "config.set",
            json!({
                "key": key,
                "value": value,
                "confirm_token": tok,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await
}

#[tokio::test]
async fn wave54_rebind_conflict_rollback_tun_drain_and_15s_deadman_rollback() {
    let port_a = free_loopback_port();
    let (handle, client, dir, _sov_root) = spawn_isolated_daemon(Some(port_a)).await;

    let set_a = set_with_token(&client, "mixed_port", json!(port_a), "R2").await;
    assert_eq!(set_a.code, ResponseCode::Ok);

    // 1. Real TCP port conflict on port_busy -> fail-closed auto-rollback to port_a!
    let conflict_holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let port_busy = conflict_holder.local_addr().unwrap().port();
    let res_busy = set_with_token(&client, "mixed_port", json!(port_busy), "R2").await;
    assert_eq!(res_busy.code, ResponseCode::Conflict);
    assert_eq!(res_busy.facts["error_code"], "APPLY_FAILED");
    assert_eq!(res_busy.facts["rolled_back"], true);
    let cur = client
        .call("config.get", json!({ "key": "mixed_port" }))
        .await;
    assert_eq!(cur.facts["value"], port_a);
    assert!(TcpStream::connect(("127.0.0.1", port_a)).is_ok());
    drop(conflict_holder);

    // 2. Real live rebind to free port_b succeeds and binds 127.0.0.1:port_b!
    let port_b = free_loopback_port();
    let res_b = set_with_token(&client, "mixed_port", json!(port_b), "R2").await;
    assert_eq!(res_b.code, ResponseCode::Ok);
    assert_eq!(res_b.facts["mixed_listen"], format!("127.0.0.1:{port_b}"));
    assert!(TcpStream::connect(("127.0.0.1", port_b)).is_ok());

    // 3. Tier 3 WorkerDrain (tun_enabled): graceful switch & privilege-safe fallback.
    let res_tun_on = set_with_token(&client, "tun_enabled", json!(true), "R2").await;
    assert_eq!(res_tun_on.code, ResponseCode::Ok);
    assert_eq!(res_tun_on.facts["tun_state"]["desired_enabled"], true);
    assert_eq!(res_tun_on.facts["tun_state"]["drain_generations"], 1);
    let res_tun_off = set_with_token(&client, "tun_enabled", json!(false), "R2").await;
    assert_eq!(res_tun_off.code, ResponseCode::Ok);
    assert_eq!(res_tun_off.facts["tun_state"]["drain_generations"], 2);
    assert_eq!(res_tun_off.facts["tun_state"]["degraded"], false);

    // 4. Tier 4 Dead-Man's Switch (exit_outbound, schema confirm_window_sec=15):
    handle.runtime.iceberg.set_deadman_override_ms(200);
    let res_hk = set_with_token(&client, "exit_outbound", json!("hk-edge"), "R2").await;
    assert_eq!(res_hk.code, ResponseCode::Ok);
    assert_eq!(res_hk.facts["receipt"]["deadman"]["confirm_window_sec"], 15);
    assert_eq!(
        handle.control_plane.status().await.selected_outbound,
        "hk-edge"
    );

    tokio::time::sleep(Duration::from_millis(450)).await;
    let after = client
        .call("config.get", json!({ "key": "exit_outbound" }))
        .await;
    assert_eq!(after.facts["value"], "auto");
    assert_eq!(
        handle.control_plane.status().await.selected_outbound,
        "auto"
    );
    let sys_a = client
        .call("config.audit", json!({ "actor_kind": "system" }))
        .await;
    assert!(sys_a.facts["count"].as_u64().unwrap() >= 1);

    // 5. Confirming within the window keeps the new exit_outbound; undo restores cleanly.
    let res_sg = set_with_token(&client, "exit_outbound", json!("sg-edge"), "R2").await;
    assert_eq!(res_sg.code, ResponseCode::Ok);
    let tx_id = res_sg.facts["receipt"]["tx_id"]
        .as_str()
        .unwrap()
        .to_string();
    let conf = client
        .call("config.confirm", json!({ "tx_id": tx_id }))
        .await;
    assert_eq!(conf.code, ResponseCode::Ok);
    tokio::time::sleep(Duration::from_millis(350)).await;
    let persisted = client
        .call("config.get", json!({ "key": "exit_outbound" }))
        .await;
    assert_eq!(persisted.facts["value"], "sg-edge");

    let undone = client
        .call(
            "config.undo",
            json!({ "tx_id": tx_id, "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(undone.code, ResponseCode::Ok);
    let restored = client
        .call("config.get", json!({ "key": "exit_outbound" }))
        .await;
    assert_eq!(restored.facts["value"], "auto");

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
