//! Wave 2 Slice A E2E Test Part 2:
//! - Private Mesh extended RPCs & Stealth Mode (`shields_up`, `mesh.device_update`, `mesh.subnet_*`, `mesh.relay_*`)
//! - Open Access config RPCs (`open_access.status/set/acl_set`, `open-access.json`)
//! - Encrypted `.flxbackup` export/import (roundtrip, wrong passphrase rejection, magic header `FLXBAK01`)

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use flx_core::FLX_BACKUP_MAGIC;
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;

fn unique_dir(tag: &str) -> PathBuf {
    let mut rnd = [0u8; 4];
    let _ = getrandom::fill(&mut rnd);
    let hex: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    let dir = std::env::temp_dir().join(format!("flx-v1-a2-{tag}-{hex}"));
    let _ = fs::create_dir_all(&dir);
    dir
}

#[tokio::test]
async fn wave2_slice_a_mesh_open_access_and_encrypted_backup() {
    let dir = unique_dir("mesh-bak");
    let cfg = DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    };
    let handle = start_daemon(cfg).await.expect("start daemon");
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), Some("en".into()));

    // 1. Private Mesh Extended RPCs & Stealth Mode (`shields_up`)
    let md = client
        .call(
            "mesh.device_update",
            json!({
                "id": "self",
                "name": "MacBook-Pro-V1",
                "circles": ["personal"],
                "lan_ips": { "personal": "100.64.0.10" },
                "allow_exit_node": true,
                "share_local_subnet": true,
                "subnet_cidrs": ["192.168.50.0/24"],
                "shields_up": true
            }),
        )
        .await;
    assert_eq!(md.code, ResponseCode::Ok);
    assert_eq!(md.facts["device"]["shields_up"].as_bool(), Some(true));
    assert_eq!(md.facts["device"]["name"].as_str(), Some("MacBook-Pro-V1"));

    let ms = client.call("mesh.status", json!({})).await;
    assert_eq!(ms.code, ResponseCode::Ok);
    assert_eq!(ms.facts["mesh"]["shields_up"].as_bool(), Some(true));
    {
        let mut mesh = handle.runtime.mesh.write().await;
        mesh.expose_port(17322, vec!["peer-a".into()], "mgo", false)
            .unwrap();
        assert!(mesh.authorize_inbound_peer(17322, "peer-a").is_err());
        mesh.set_shields_up(false);
        assert!(mesh.authorize_inbound_peer(17322, "peer-a").is_ok());
        mesh.set_shields_up(true);
    }

    let sub_adv = client
        .call(
            "mesh.subnet_set",
            json!({
                "gateway_peer_id": "peer-office",
                "gateway_virtual_ip": "100.64.0.88",
                "cidr": "10.20.0.0/16",
                "metric": 50
            }),
        )
        .await;
    assert_eq!(sub_adv.code, ResponseCode::Ok);
    assert_eq!(
        sub_adv.facts["route"]["state"].as_str(),
        Some("pending_approval")
    );

    let sub_app = client
        .call(
            "mesh.subnet_approve",
            json!({ "gateway_peer_id": "peer-office", "cidr": "10.20.0.0/16", "approve": true }),
        )
        .await;
    assert_eq!(sub_app.code, ResponseCode::Ok);
    assert_eq!(sub_app.facts["route"]["state"].as_str(), Some("approved"));

    let sub_lst = client.call("mesh.subnet_list", json!({})).await;
    assert_eq!(sub_lst.code, ResponseCode::Ok);
    assert_eq!(
        sub_lst.facts["approved_routes"].as_array().unwrap().len(),
        1
    );

    let rel_set = client
        .call(
            "mesh.relay_set",
            json!({ "url": "tls://relay-custom.example.com:443", "region": "tokyo" }),
        )
        .await;
    assert_eq!(rel_set.code, ResponseCode::Ok);
    assert_eq!(
        rel_set.facts["custom_relay_url"].as_str(),
        Some("tls://relay-custom.example.com:443")
    );
    let rel_lst = client.call("mesh.relay_list", json!({})).await;
    assert_eq!(
        rel_lst.facts["best_relay"]["url"].as_str(),
        Some("tls://relay-custom.example.com:443")
    );

    // 2. Open Access Config RPCs
    let oa_set = client
        .call(
            "open_access.set",
            json!({
                "stdio_enabled": true,
                "http_enabled": true,
                "http_port": 7899,
                "http_lan_circles": ["personal"],
                "timeout_sec": 20,
                "global_policy": "read_only"
            }),
        )
        .await;
    assert_eq!(oa_set.code, ResponseCode::Ok);
    assert_eq!(oa_set.facts["http_port"].as_u64(), Some(7899));
    assert_eq!(oa_set.facts["global_policy"].as_str(), Some("read_only"));

    let oa_acl = client
        .call(
            "open_access.acl_set",
            json!({
                "capability": "flx_sysproxy_set",
                "enabled": false,
                "resource": "sub:airport-a",
                "policy": "deny_all"
            }),
        )
        .await;
    assert_eq!(oa_acl.code, ResponseCode::Ok);
    assert_eq!(
        oa_acl.facts["disabled_capabilities"].as_array().unwrap()[0].as_str(),
        Some("flx_sysproxy_set")
    );
    assert_eq!(
        oa_acl.facts["resource_acls"]["sub:airport-a"].as_str(),
        Some("deny_all")
    );
    assert!(dir.join("open-access.json").exists());

    // 3. Seed a ruleset + node, export encrypted `.flxbackup`, mutate, and verify atomic restore
    let r_up = client
        .call(
            "ruleset.upsert",
            json!({ "name": "Backup Set", "url": "https://example.com/r.yaml" }),
        )
        .await;
    assert_eq!(r_up.code, ResponseCode::Ok);
    let rs_id = r_up.facts["ruleset"]["id"].as_str().unwrap().to_string();

    let backup_path = dir.join("migration.flxbackup");
    let exp = client
        .call(
            "backup.export",
            json!({ "path": backup_path.to_string_lossy(), "passphrase": "v1-strong-passphrase" }),
        )
        .await;
    assert_eq!(exp.code, ResponseCode::Ok);
    let raw_bak = fs::read(&backup_path).expect("backup file exists");
    assert_eq!(&raw_bak[0..8], FLX_BACKUP_MAGIC);

    // Mutate state before restore
    let _ = client.call("ruleset.remove", json!({ "id": rs_id })).await;
    let _ = client
        .call(
            "open_access.set",
            json!({ "http_enabled": false, "http_port": 7891 }),
        )
        .await;
    let _ = client
        .call(
            "mesh.device_update",
            json!({ "id": "self", "shields_up": false }),
        )
        .await;

    // Wrong passphrase rejected without mutating state
    let bad_imp = client
        .call(
            "backup.import",
            json!({ "path": backup_path.to_string_lossy(), "passphrase": "wrong-pass" }),
        )
        .await;
    assert_eq!(bad_imp.code, ResponseCode::InvalidArgument);

    // Correct passphrase restores rulesets, open_access, and shields_up
    let ok_imp = client
        .call(
            "backup.import",
            json!({ "path": backup_path.to_string_lossy(), "passphrase": "v1-strong-passphrase" }),
        )
        .await;
    assert_eq!(ok_imp.code, ResponseCode::Ok);
    assert_eq!(ok_imp.facts["restored"].as_bool(), Some(true));

    let rs_after = client.call("ruleset.list", json!({})).await;
    assert_eq!(rs_after.facts["remote_sets"].as_array().unwrap().len(), 1);
    let oa_after = client.call("open_access.status", json!({})).await;
    assert_eq!(oa_after.facts["http_enabled"].as_bool(), Some(true));
    assert_eq!(oa_after.facts["http_port"].as_u64(), Some(7899));
    let ms_after = client.call("mesh.status", json!({})).await;
    assert_eq!(ms_after.facts["mesh"]["shields_up"].as_bool(), Some(true));

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
