//! Wave 87A GeoIP/GeoSite atomic hot-reload (with SSRF & malformed rollback) and `.flx` MagicDNS
//! physical cross-circle isolation + Split-DNS anti-poisoning E2E suite.

use std::fs;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::routing::{GeoPackSnapshot, GeoPackSource};
use flx_i18n::ResponseCode;
use serde_json::json;

use super::helpers::{seed_circle_peer, spawn_geo_http_server, spawn_w87a_daemon};

pub async fn run_geo_and_magicdns_suite() {
    let (dir, handle, client) = spawn_w87a_daemon("geo-dns", false).await;
    handle
        .runtime
        .wave18
        .geo_pack
        .set_path(dir.join("geo.json"));

    let (personal_fqdn, personal_ip) = seed_circle_peer(&handle, "personal", "p-mac", "mac").await;
    let (work_fqdn, work_ip) = seed_circle_peer(&handle, "work", "w-db", "db").await;

    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "actor_kind": "human", "payload": "http://198.51.100.30:8080#exit-us\n" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "actor_kind": "human", "outbound": "exit-us" })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 1. GeoIP/GeoSite atomic hot-reload + SSRF guard + malformed/tampered rollback.
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let v2 = GeoPackSnapshot::build_verified(
        "geo-w87a-v2",
        now_secs,
        &[("114.114.114.0/24", "CN"), ("203.0.113.0/24", "CN")],
        &[("corp-cn.wave87.test", "CN"), ("google.com", "GLOBAL")],
        GeoPackSource::Disk,
        false,
    )
    .unwrap();
    let v2_bytes = Arc::new(v2.to_canonical_json_bytes().unwrap());
    let v2_addr = spawn_geo_http_server("200 OK", v2_bytes).await;

    // Production SSRF guard MUST block loopback fetch and preserve builtin pack.
    assert!(!handle.runtime.allow_loopback_sub_fetch());
    let ssrf_upd = client
        .call(
            "rules.geosite_update",
            json!({ "url": format!("http://{v2_addr}/geo.json"), "force": true }),
        )
        .await;
    assert_eq!(ssrf_upd.code, ResponseCode::Ok);
    assert_eq!(
        ssrf_upd.facts["update"]["degraded_to_existing"],
        json!(true)
    );
    assert_eq!(
        ssrf_upd.facts["update"]["active_version"],
        json!("builtin-v1")
    );

    // Enable test-only loopback fetch -> atomic hot-reload to v2 succeeds!
    handle.runtime.with_loopback_sub_fetch_allowed();
    let ok_upd = client
        .call(
            "rules.geosite_update",
            json!({
                "url": format!("http://{v2_addr}/geo.json"),
                "expected_sha256": v2.sha256,
                "force": true
            }),
        )
        .await;
    assert_eq!(ok_upd.code, ResponseCode::Ok, "ok_upd={ok_upd:?}");
    assert_eq!(ok_upd.facts["update"]["outcome"], json!("hot_reloaded"));
    assert_eq!(
        ok_upd.facts["update"]["active_version"],
        json!("geo-w87a-v2")
    );

    let st = client
        .call(
            "rules.geosite_status",
            json!({ "query_domain": "app.corp-cn.wave87.test", "query_ip": "203.0.113.42" }),
        )
        .await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["geosite"]["pack_version"], json!("geo-w87a-v2"));
    assert_eq!(st.facts["matched_domain_tag"], json!("CN"));
    assert_eq!(st.facts["matched_ip_tag"], json!("CN"));

    // Live routing + Split-DNS immediately honor hot-reloaded GeoSite/GeoIP CN entries!
    let t_cn = client
        .call(
            "rules.test",
            json!({ "target": "https://app.corp-cn.wave87.test/ok" }),
        )
        .await;
    assert_eq!(t_cn.facts["target_outbound"], json!("direct"));
    assert_eq!(t_cn.facts["dns_split_route"], json!("cn_direct_dns"));

    // Malformed JSON -> fail-closed rollback keeps v2 intact without interrupting routing!
    let bad_addr = spawn_geo_http_server("200 OK", Arc::new(b"{not-valid-json".to_vec())).await;
    let bad_upd = client
        .call(
            "rules.geosite_update",
            json!({ "url": format!("http://{bad_addr}/bad.json"), "force": true }),
        )
        .await;
    assert_eq!(bad_upd.facts["update"]["degraded_to_existing"], json!(true));
    assert_eq!(
        bad_upd.facts["update"]["active_version"],
        json!("geo-w87a-v2")
    );
    assert_eq!(
        client
            .call("rules.test", json!({ "target": "app.corp-cn.wave87.test" }))
            .await
            .facts["target_outbound"],
        json!("direct")
    );

    // 2. `.flx` MagicDNS physical cross-circle isolation (both `dns.explain_split` & `dns.resolve`).
    let fake_before = handle.runtime.dns.stats().fake_ip_entries;
    let res_same = client
        .call(
            "dns.resolve",
            json!({ "domain": personal_fqdn, "circle_id": "personal" }),
        )
        .await;
    assert_eq!(res_same.code, ResponseCode::Ok, "res_same={res_same:?}");
    assert_eq!(res_same.facts["magic_dns"], json!(true));
    assert_eq!(
        res_same.facts["resolution"]["ip"],
        json!(personal_ip.to_string())
    );
    assert_eq!(res_same.facts["resolution"]["fake_ip"], json!(false));

    // Circle A (`personal`) querying Circle B (`work`) -> NXDOMAIN / denied, ZERO IP leak, ZERO Fake-IP!
    let exp_cross = client
        .call(
            "dns.explain_split",
            json!({ "domain": work_fqdn, "circle_id": "personal" }),
        )
        .await;
    assert_eq!(exp_cross.facts["magic_dns_allowed"], json!(false));
    assert_eq!(
        exp_cross.facts["reason"],
        json!("cross_circle_magic_dns_denied")
    );
    assert!(exp_cross.facts["resolved_ip"].is_null());
    let res_cross = client
        .call(
            "dns.resolve",
            json!({ "domain": work_fqdn, "circle_id": "personal" }),
        )
        .await;
    assert_eq!(res_cross.code, ResponseCode::NotFound);
    assert!(
        !serde_json::to_string(&res_cross)
            .unwrap()
            .contains(&work_ip.to_string())
    );
    assert_eq!(handle.runtime.dns.stats().fake_ip_entries, fake_before);

    // Circle B (`work`) resolves its own device, cannot resolve Circle A (`personal`).
    let res_work = client
        .call(
            "dns.resolve",
            json!({ "domain": work_fqdn, "circle_id": "work" }),
        )
        .await;
    assert_eq!(res_work.code, ResponseCode::Ok);
    assert_eq!(
        res_work.facts["resolution"]["ip"],
        json!(work_ip.to_string())
    );
    assert_eq!(
        client
            .call(
                "dns.resolve",
                json!({ "domain": personal_fqdn, "circle_id": "work" })
            )
            .await
            .code,
        ResponseCode::NotFound
    );

    // 3. Split-DNS anti-poisoning synergy.
    let pois = client
        .call(
            "dns.explain_split",
            json!({
                "domain": "api.openai.com",
                "answer_ips": ["127.0.0.1", "10.0.0.1", "64:ff9b::c000:201", "198.18.0.9", "104.18.7.192"]
            }),
        )
        .await;
    assert_eq!(pois.code, ResponseCode::Ok);
    assert_eq!(pois.facts["route"], json!("overseas_encrypted_dns"));
    assert_eq!(pois.facts["poisoned"], json!(true));
    assert_eq!(pois.facts["blocked_ips"].as_array().unwrap().len(), 4);
    assert_eq!(pois.facts["sanitized_ips"], json!(["104.18.7.192"]));

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
