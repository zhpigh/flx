//! Zero-mock E2E regression tests for Wave 72 P2-1:
//! - Non-canonical IPv6 hop-to-hop and hop-to-target loop rejection (`[::1]` vs `[0:0::1]`)
//! - Circle peer FQDN <-> virtual IP alias loop rejection in `via_hops` and against final target

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::link_core::{LinkCoreClient, TunnelOpenParams, open_tunnel_with};
use flx_daemon::{DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;

async fn spawn_daemon(tag: &str) -> (DaemonHandle, LinkCoreClient, PathBuf) {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w72-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let token = fs::read_to_string(&tok_file).unwrap().trim().to_string();
    let link = LinkCoreClient::new(&sock, token, Some("en".into()));
    (handle, link, dir)
}

async fn add_circle_peer(h: &DaemonHandle, circle_id: &str, peer_id: &str, dev: &str) -> String {
    let owner = Actor::Human("owner".into());
    let mut c = h.runtime.wave31.circles.write().await;
    if c.get_circle(circle_id).is_none() {
        c.create_circle(circle_id, circle_id, &owner).unwrap();
    }
    c.add_peer(circle_id, peer_id, dev, &owner).unwrap().fqdn
}

#[tokio::test]
async fn p2_1_non_canonical_ipv6_and_circle_fqdn_ip_alias_loops_rejected_e2e() {
    let (h, link, dir) = spawn_daemon("loop-norm").await;
    let home_fqdn = add_circle_peer(&h, "personal", "peer-home", "home").await;
    let home_ip = {
        let circles = h.runtime.wave31.circles.read().await;
        circles
            .get_circle("personal")
            .unwrap()
            .peers
            .iter()
            .find(|p| p.peer_id == "peer-home")
            .unwrap()
            .virtual_ip
            .to_string()
    };

    // 1. Non-canonical public IPv6 duplicate hops rejected.
    let resp_v6_dup = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: "198.51.100.50".into(),
            target_port: 5432,
            via: Some("direct".into()),
            owner_app: Some("sen".into()),
            via_hops: vec![
                "[2001:4860:4860::8888]:1080".into(),
                "[2001:4860:4860:0000:0000:0000:0000:8888]:1081".into(),
            ],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        resp_v6_dup.code,
        ResponseCode::InvalidArgument,
        "{resp_v6_dup:?}"
    );

    // 2. Non-canonical public IPv6 hop looping back to final target rejected.
    let resp_v6_target = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: "2001:4860:4860::8888".into(),
            target_port: 5432,
            via: Some("direct".into()),
            owner_app: Some("sen".into()),
            via_hops: vec!["[2001:4860:4860:0:0:0:0:8888]:5432".into()],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        resp_v6_target.code,
        ResponseCode::InvalidArgument,
        "{resp_v6_target:?}"
    );

    // 3. Non-canonical loopback IPv6 `[::1]` vs `[0:0::1]` rejected even when test loopback is enabled.
    h.runtime.tunnels.set_allow_loopback_for_test(true);
    h.runtime.tunnels.set_allow_loopback_hops_for_test(true);
    let resp_lb_v6_dup = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: "127.0.0.1".into(),
            target_port: 5432,
            via: Some("direct".into()),
            owner_app: Some("sen".into()),
            via_hops: vec!["[::1]:1080".into(), "[0:0::1]:1081".into()],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        resp_lb_v6_dup.code,
        ResponseCode::InvalidArgument,
        "{resp_lb_v6_dup:?}"
    );

    // 4. Circle FQDN <-> virtual IP alias loop: hop uses FQDN, target uses peer virtual IP (same port).
    let resp_fqdn_to_ip = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: home_ip.clone(),
            target_port: 5432,
            via: Some("circle:personal".into()),
            owner_app: Some("sen".into()),
            via_hops: vec![format!("{home_fqdn}:5432")],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        resp_fqdn_to_ip.code,
        ResponseCode::InvalidArgument,
        "{resp_fqdn_to_ip:?}"
    );

    // 5. Reverse circle alias loop: hop uses peer virtual IP, target uses FQDN (same port).
    let resp_ip_to_fqdn = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: home_fqdn.clone(),
            target_port: 5432,
            via: Some("circle:personal".into()),
            owner_app: Some("sen".into()),
            via_hops: vec![format!("{home_ip}:5432")],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        resp_ip_to_fqdn.code,
        ResponseCode::InvalidArgument,
        "{resp_ip_to_fqdn:?}"
    );

    // 6. Hop-to-hop circle alias duplicate: hop1 uses FQDN, hop2 uses same peer's virtual IP.
    let resp_hop_alias = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: "198.51.100.50".into(),
            target_port: 5432,
            via: Some("circle:personal".into()),
            owner_app: Some("sen".into()),
            via_hops: vec![format!("{home_fqdn}:1080"), format!("{home_ip}:1081")],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        resp_hop_alias.code,
        ResponseCode::InvalidArgument,
        "{resp_hop_alias:?}"
    );

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
