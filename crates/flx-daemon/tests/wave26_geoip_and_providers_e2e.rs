//! Wave 26 zero-mock daemon E2E & security negative-control suite:
//! 1. GeoIP/GeoSite silent auto-bootstrap & hot-reload over real local HTTP + real `curl -K -`,
//!    verifying CN direct / overseas proxy rule mode, corrupted SHA-256 rejection, OOM >8 MiB
//!    bomb rejection, and HTTP 500 graceful fallback to built-in pack;
//! 2. Clash `proxy-providers` & `rule-providers` controlled fetch + atomic cache + SSRF /
//!    302-redirect SSRF / path-traversal negative controls.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::config::clash_providers::{
    ClashProxyProvider, ClashRuleProvider, ProviderSourceType, RuleProviderBehavior,
};
use flx_core::routing::{
    GeoPackSnapshot, GeoPackSource, GeoUpdateOutcome, MAX_GEO_PACK_BYTES, RouteQuery,
};
use flx_core::{ControlPlane, OutboundNode, OutboundProtocol, Profile, RoutingMode};
use flx_daemon::{
    DaemonRuntime, bootstrap_or_update_geo_pack, fetch_and_cache_proxy_provider,
    fetch_and_cache_rule_provider,
};
use flx_i18n::ResponseCode;
use flx_proto::BootstrapResolver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_http_server(
    status: &'static str,
    extra_headers: &'static str,
    body: Arc<Vec<u8>>,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for _ in 0..4 {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let body = Arc::clone(&body);
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = tokio::time::timeout(Duration::from_secs(2), sock.read(&mut req)).await;
                let hdr = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&body).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    addr
}

fn make_temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("flx-w26-{tag}-{}-{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn geoip_silent_bootstrap_hot_reload_and_negative_controls_zero_mock() {
    let dir = make_temp_dir("geo");
    let geo_path = dir.join("geo-pack.json");

    let mut profile = Profile {
        mode: RoutingMode::Rule,
        selected_outbound: "hk-1".to_string(),
        ..Default::default()
    };
    profile.nodes.push(OutboundNode::new(
        "hk-1",
        OutboundProtocol::Vless,
        "198.51.100.1",
        443,
        None,
        Default::default(),
    ));
    let cp = ControlPlane::new(profile, Duration::from_secs(10));
    let rt = DaemonRuntime::new(cp);
    rt.set_allow_loopback_sub_fetch_for_test(true);
    rt.wave18.geo_pack.set_path(geo_path.clone());

    let resolver = BootstrapResolver::global();

    // 1. Before bootstrap: built-in starter pack routes CN direct (114.114.114.114 / baidu.com)
    //    and overseas (8.8.8.8 / google.com / 203.0.113.42 / app.corp-cn.test) to proxy hk-1.
    let snap_before = rt.cp.routing_snapshot().await;
    assert_eq!(
        snap_before
            .engine
            .resolve(
                RoutingMode::Rule,
                "hk-1",
                &RouteQuery::new(None, Some(IpAddr::V4(Ipv4Addr::new(114, 114, 114, 114))))
            )
            .outbound,
        "direct"
    );
    assert_eq!(
        snap_before
            .engine
            .resolve(
                RoutingMode::Rule,
                "hk-1",
                &RouteQuery::new(
                    Some("google.com".into()),
                    Some(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)))
                )
            )
            .outbound,
        "hk-1"
    );
    assert_eq!(
        snap_before
            .engine
            .resolve(
                RoutingMode::Rule,
                "hk-1",
                &RouteQuery::new(Some("app.corp-cn.test".into()), None)
            )
            .outbound,
        "hk-1"
    );

    // 2. Upstream outage (HTTP 500) degrades gracefully to built-in pack without blocking proxy
    let err_addr =
        spawn_http_server("500 Internal Server Error", "", Arc::new(b"down".to_vec())).await;
    let err_rep = bootstrap_or_update_geo_pack(
        &rt,
        &format!("http://{err_addr}/geo-pack.json"),
        None,
        false,
        86_400,
        5,
        &resolver,
    )
    .await;
    assert_eq!(err_rep.outcome, GeoUpdateOutcome::DegradedToExisting);
    assert!(err_rep.degraded_to_existing);
    assert_eq!(err_rep.active_source, GeoPackSource::Builtin);

    // 3. Valid full GeoPack served over real HTTP -> silent bootstrap hot-reloads & persists atomically
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let new_pack = GeoPackSnapshot::build_verified(
        "geo-2026-w26",
        now_secs,
        &[
            ("114.114.114.0/24", "CN"),
            ("203.0.113.0/24", "CN"),
            ("8.8.8.0/24", "US"),
        ],
        &[("corp-cn.test", "CN"), ("google.com", "GLOBAL")],
        GeoPackSource::Disk,
        false,
    )
    .unwrap();
    let valid_bytes = Arc::new(new_pack.to_canonical_json_bytes().unwrap());
    let valid_sha = new_pack.sha256.clone();

    let ok_addr =
        spawn_http_server("200 OK", "Content-Type: application/json\r\n", valid_bytes).await;
    let ok_rep = bootstrap_or_update_geo_pack(
        &rt,
        &format!("http://{ok_addr}/geo-pack.json"),
        Some(&valid_sha),
        false, // silent first-time bootstrap triggers because active source == Builtin
        86_400,
        5,
        &resolver,
    )
    .await;
    assert_eq!(ok_rep.outcome, GeoUpdateOutcome::HotReloaded);
    assert!(!ok_rep.degraded_to_existing);
    assert_eq!(ok_rep.active_version, "geo-2026-w26");
    assert_eq!(ok_rep.active_sha256, valid_sha);
    assert!(geo_path.exists());

    // Live RoutingEngine immediately routes newly added CN IP & domain direct, overseas to hk-1
    let snap_after = rt.cp.routing_snapshot().await;
    assert_eq!(
        snap_after
            .engine
            .resolve(
                RoutingMode::Rule,
                "hk-1",
                &RouteQuery::new(None, Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 42))))
            )
            .outbound,
        "direct"
    );
    assert_eq!(
        snap_after
            .engine
            .resolve(
                RoutingMode::Rule,
                "hk-1",
                &RouteQuery::new(Some("app.corp-cn.test".into()), None)
            )
            .outbound,
        "direct"
    );
    assert_eq!(
        snap_after
            .engine
            .resolve(
                RoutingMode::Rule,
                "hk-1",
                &RouteQuery::new(
                    Some("google.com".into()),
                    Some(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)))
                )
            )
            .outbound,
        "hk-1"
    );

    // 4. Subsequent non-forced check within interval reports UpToDate without refetching
    let skip_rep = bootstrap_or_update_geo_pack(
        &rt,
        &format!("http://{err_addr}/geo-pack.json"),
        None,
        false,
        86_400,
        5,
        &resolver,
    )
    .await;
    assert_eq!(skip_rep.outcome, GeoUpdateOutcome::UpToDate);

    // 5. Negative control: corrupted SHA-256 rejected, previous verified pack preserved
    let tampered = String::from_utf8(new_pack.to_canonical_json_bytes().unwrap())
        .unwrap()
        .replace("corp-cn.test", "evil-tampered.test");
    let bad_sha_addr = spawn_http_server("200 OK", "", Arc::new(tampered.into_bytes())).await;
    let bad_sha_rep = bootstrap_or_update_geo_pack(
        &rt,
        &format!("http://{bad_sha_addr}/tampered.json"),
        Some(&valid_sha),
        true,
        86_400,
        5,
        &resolver,
    )
    .await;
    assert_eq!(bad_sha_rep.outcome, GeoUpdateOutcome::DegradedToExisting);
    assert_eq!(bad_sha_rep.active_version, "geo-2026-w26");
    assert_eq!(bad_sha_rep.active_sha256, valid_sha);

    // 6. Negative control: > MAX_GEO_PACK_BYTES (8 MiB) OOM bomb rejected cleanly
    let oversized = Arc::new(vec![b'A'; (MAX_GEO_PACK_BYTES as usize) + 131_072]);
    let oom_addr = spawn_http_server("200 OK", "", oversized).await;
    let oom_rep = bootstrap_or_update_geo_pack(
        &rt,
        &format!("http://{oom_addr}/bomb.json"),
        None,
        true,
        86_400,
        5,
        &resolver,
    )
    .await;
    assert_eq!(oom_rep.outcome, GeoUpdateOutcome::DegradedToExisting);
    assert_eq!(oom_rep.active_version, "geo-2026-w26");

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn clash_providers_safe_fetch_cache_and_ssrf_negative_controls() {
    let dir = make_temp_dir("providers");
    let resolver = BootstrapResolver::global();

    // 1. Valid proxy-provider & rule-provider served over real local HTTP
    let proxy_body = Arc::new(
        b"proxies:\n  - { name: 'prov-jp-1', type: vless, server: 198.51.100.77, port: 443, uuid: 11111111-1111-1111-1111-111111111111 }\n"
            .to_vec(),
    );
    let proxy_addr = spawn_http_server("200 OK", "", proxy_body).await;
    let pp = ClashProxyProvider {
        name: "airport-a".into(),
        source_type: ProviderSourceType::Http,
        url: Some(format!("http://{proxy_addr}/proxies.yaml")),
        path: Some("proxies/airport-a.yaml".into()),
        interval_secs: 3600,
        health_check_url: None,
        health_check_interval_secs: None,
    };
    let fetched_pp = fetch_and_cache_proxy_provider(&pp, &dir, 5, true, &resolver)
        .await
        .expect("proxy-provider fetch must succeed");
    assert_eq!(fetched_pp.nodes.len(), 1);
    assert_eq!(fetched_pp.nodes[0].name, "prov-jp-1");
    assert!(dir.join("proxies/airport-a.yaml").exists());

    let rule_body =
        Arc::new(b"payload:\n  - '+.blocked-ad.test'\n  - 'pixel.tracker.test'\n".to_vec());
    let rule_addr = spawn_http_server("200 OK", "", rule_body).await;
    let rp = ClashRuleProvider {
        name: "ads".into(),
        source_type: ProviderSourceType::Http,
        behavior: RuleProviderBehavior::Domain,
        url: Some(format!("http://{rule_addr}/ads.yaml")),
        path: Some("rules/ads.yaml".into()),
        interval_secs: 86_400,
    };
    let fetched_rp = fetch_and_cache_rule_provider(&rp, "REJECT", &dir, 5, true, &resolver)
        .await
        .expect("rule-provider fetch must succeed");
    assert_eq!(fetched_rp.rules.len(), 2);
    assert!(dir.join("rules/ads.yaml").exists());

    // 2. Negative control: SSRF URLs blocked when allow_loopback_initial == false
    for ssrf_url in [
        format!("http://{rule_addr}/ssrf.yaml"),
        "http://169.254.169.254/latest/meta-data/".to_string(),
        "http://10.0.0.1/internal.yaml".to_string(),
        "http://192.168.1.1/router.yaml".to_string(),
        "file:///etc/passwd".to_string(),
    ] {
        let evil_rp = ClashRuleProvider {
            name: "ssrf".into(),
            source_type: ProviderSourceType::Http,
            behavior: RuleProviderBehavior::Domain,
            url: Some(ssrf_url.clone()),
            path: Some("rules/ssrf.yaml".into()),
            interval_secs: 3600,
        };
        let err = fetch_and_cache_rule_provider(&evil_rp, "DIRECT", &dir, 3, false, &resolver)
            .await
            .unwrap_err();
        assert_eq!(
            err.code,
            ResponseCode::InvalidArgument,
            "SSRF rule-provider URL must be blocked: {ssrf_url}"
        );
    }

    // 3. Negative control: 302 redirect to loopback SSRF blocked even when initial loopback is allowed
    let redirect_hdr =
        Box::leak(format!("Location: http://{rule_addr}/secret.yaml\r\n").into_boxed_str());
    let redir_addr = spawn_http_server("302 Found", redirect_hdr, Arc::new(Vec::new())).await;
    let redir_rp = ClashRuleProvider {
        name: "redir-ssrf".into(),
        source_type: ProviderSourceType::Http,
        behavior: RuleProviderBehavior::Domain,
        url: Some(format!("http://{redir_addr}/start")),
        path: Some("rules/redir.yaml".into()),
        interval_secs: 3600,
    };
    assert!(
        fetch_and_cache_rule_provider(&redir_rp, "DIRECT", &dir, 3, true, &resolver)
            .await
            .is_err()
    );

    // 4. Negative control: malicious path traversal on `type: file` provider rejected
    let evil_file_rp = ClashRuleProvider {
        name: "traversal".into(),
        source_type: ProviderSourceType::File,
        behavior: RuleProviderBehavior::Domain,
        url: None,
        path: Some("../../etc/passwd".into()),
        interval_secs: 3600,
    };
    assert!(
        fetch_and_cache_rule_provider(&evil_file_rp, "DIRECT", &dir, 3, false, &resolver)
            .await
            .is_err()
    );

    let _ = fs::remove_dir_all(&dir);
}
