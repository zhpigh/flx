//! Shared test harness and anti-poisoning split-DNS + FEC negative-control helpers for Wave 73 E2E.

use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{Actor, DnsUpstreamRoute};
use flx_daemon::link_core::{
    DnsExplainSplitParams, DnsFlushCacheParams, LinkCoreClient, StreamFecEncodeParams,
    StreamFecRecoverParams, StreamFecRecoverShard, dns_cache_stats, dns_explain_split,
    dns_flush_cache, stream_fec_encode, stream_fec_recover,
};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, MAX_FEC_BLOCKS, encode_standard_base64, start_daemon,
};
use flx_i18n::ResponseCode;
use flx_mesh::{CircleManager, RealtimeFecCodec, RealtimeFecProfile, encode_hex};
use serde_json::json;

#[allow(dead_code)]
pub fn sign_fec_shard_2_1(
    circles: &CircleManager,
    stream_id: &str,
    sender: &str,
    block_id: u64,
    shard_index: usize,
    expires_at_ms: u64,
    raw_shard: &[u8],
) -> StreamFecRecoverShard {
    let payload_b64 = encode_standard_base64(raw_shard);
    let mut mac_in = Vec::new();
    mac_in.extend_from_slice(b"sovereign.stream.v1:fec\0");
    for s in ["personal", stream_id, sender, payload_b64.as_str()] {
        mac_in.extend_from_slice(&(s.len() as u32).to_be_bytes());
        mac_in.extend_from_slice(s.as_bytes());
    }
    mac_in.extend_from_slice(&block_id.to_be_bytes());
    mac_in.extend_from_slice(&(shard_index as u16).to_be_bytes());
    mac_in.extend_from_slice(&2u16.to_be_bytes());
    mac_in.extend_from_slice(&1u16.to_be_bytes());
    mac_in.extend_from_slice(&expires_at_ms.to_be_bytes());
    let mac = circles
        .authenticate_circle_frame("personal", &mac_in)
        .unwrap();
    StreamFecRecoverShard {
        shard_index,
        payload_b64,
        circle_mac: encode_hex(&mac),
    }
}

#[allow(dead_code)]
pub fn pack_fec_shards_2_1(frames: &[&[u8]]) -> Vec<Vec<u8>> {
    let shard_len = frames.iter().map(|f| f.len()).max().unwrap() + 4;
    let mut data: Vec<Vec<u8>> = frames
        .iter()
        .map(|f| {
            let mut buf = vec![0u8; shard_len];
            buf[..4].copy_from_slice(&(f.len() as u32).to_be_bytes());
            buf[4..4 + f.len()].copy_from_slice(f);
            buf
        })
        .collect();
    let profile = RealtimeFecProfile::new(frames.len(), 1).unwrap();
    let refs: Vec<&[u8]> = data.iter().map(Vec::as_slice).collect();
    data.extend(RealtimeFecCodec::new(profile).encode_parity(&refs).unwrap());
    data
}

pub fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w73-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_daemon(tag: &str) -> (DaemonHandle, DaemonClient, LinkCoreClient, PathBuf) {
    let dir = unique_tmp_dir(tag);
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
    let client = DaemonClient::new(&sock, token.clone(), Some("en".into()));
    let link = LinkCoreClient::new(&sock, token, Some("en".into()));
    (handle, client, link, dir)
}

pub async fn add_circle_peer(
    h: &DaemonHandle,
    circle_id: &str,
    peer_id: &str,
    device_name: &str,
    online: bool,
) -> (String, Ipv4Addr) {
    let owner = Actor::Human("owner".into());
    let mut c = h.runtime.wave31.circles.write().await;
    if c.get_circle(circle_id).is_none() {
        c.create_circle(circle_id, circle_id, &owner).unwrap();
    }
    let peer = c.add_peer(circle_id, peer_id, device_name, &owner).unwrap();
    if !online {
        c.disconnect_peer(circle_id, peer_id, &owner).unwrap();
    }
    (peer.fqdn, peer.virtual_ip)
}

pub async fn assert_fec_bounded_inflight(link: &LinkCoreClient, stream_id: &str, sender: &str) {
    for bid in 100..118u64 {
        let e = stream_fec_encode(
            link,
            &StreamFecEncodeParams {
                stream_id: stream_id.into(),
                frames_b64: vec![encode_standard_base64(b"aa"), encode_standard_base64(b"bb")],
                block_id: Some(bid),
                parity_shards: Some(1),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(e.code, ResponseCode::Ok);
        let sh0 = &e.facts["shards"][0];
        let partial = stream_fec_recover(
            link,
            &StreamFecRecoverParams {
                stream_id: stream_id.into(),
                block_id: bid,
                data_shards: 2,
                parity_shards: 1,
                shards: vec![StreamFecRecoverShard {
                    shard_index: 0,
                    payload_b64: sh0["payload_b64"].as_str().unwrap().to_string(),
                    circle_mac: sh0["circle_mac"].as_str().unwrap().to_string(),
                }],
                sender_peer_id: Some(sender.into()),
                direction: Some("outbound".into()),
                expires_at_ms: Some(e.facts["expires_at_ms"].as_u64().unwrap()),
                max_age_ms: None,
            },
        )
        .await;
        assert_eq!(partial.code, ResponseCode::Ok);
        assert_eq!(partial.facts["recovered"], json!(false));
        assert!(partial.facts["inflight_blocks"].as_u64().unwrap() as usize <= MAX_FEC_BLOCKS);
    }
}

pub async fn run_split_dns_e2e_suite() {
    let (h, client, link, dir) = spawn_daemon("dns").await;
    let (personal_fqdn, personal_ip) =
        add_circle_peer(&h, "personal", "peer-nas", "nas", true).await;
    let (work_fqdn, work_ip) = add_circle_peer(&h, "work", "peer-db", "db", true).await;

    let same = dns_explain_split(
        &link,
        &DnsExplainSplitParams {
            domain: personal_fqdn.clone(),
            circle_id: Some("personal".into()),
            answer_ips: Vec::new(),
        },
    )
    .await;
    assert_eq!(same.code, ResponseCode::Ok, "{same:?}");
    assert_eq!(same.facts["route"], json!("magic_dns"));
    assert_eq!(same.facts["magic_dns_allowed"], json!(true));
    assert_eq!(same.facts["resolved_ip"], json!(personal_ip.to_string()));

    let cross = dns_explain_split(
        &link,
        &DnsExplainSplitParams {
            domain: work_fqdn.clone(),
            circle_id: Some("personal".into()),
            answer_ips: Vec::new(),
        },
    )
    .await;
    assert_eq!(cross.code, ResponseCode::Ok);
    assert_eq!(cross.facts["route"], json!("magic_dns"));
    assert_eq!(cross.facts["magic_dns_allowed"], json!(false));
    assert_eq!(
        cross.facts["reason"],
        json!("cross_circle_magic_dns_denied")
    );
    assert!(cross.facts["resolved_ip"].is_null());

    let work_ok = dns_explain_split(
        &link,
        &DnsExplainSplitParams {
            domain: work_fqdn.clone(),
            circle_id: Some("work".into()),
            answer_ips: Vec::new(),
        },
    )
    .await;
    assert_eq!(work_ok.code, ResponseCode::Ok);
    assert_eq!(work_ok.facts["magic_dns_allowed"], json!(true));
    assert_eq!(work_ok.facts["resolved_ip"], json!(work_ip.to_string()));

    let cn = dns_explain_split(
        &link,
        &DnsExplainSplitParams {
            domain: "www.baidu.com".into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(cn.code, ResponseCode::Ok);
    assert_eq!(cn.facts["route"], json!("cn_direct_dns"));
    assert_eq!(cn.facts["poisoned"], json!(false));

    let poisoned = dns_explain_split(
        &link,
        &DnsExplainSplitParams {
            domain: "api.openai.com".into(),
            circle_id: None,
            answer_ips: vec![
                "127.0.0.1".into(),
                "10.0.0.1".into(),
                "64:ff9b::c000:201".into(),
                "198.18.0.5".into(),
                "104.18.7.192".into(),
            ],
        },
    )
    .await;
    assert_eq!(poisoned.code, ResponseCode::Ok, "{poisoned:?}");
    assert_eq!(poisoned.facts["route"], json!("overseas_encrypted_dns"));
    assert_eq!(poisoned.facts["poisoned"], json!(true));
    assert_eq!(poisoned.facts["blocked_ips"].as_array().unwrap().len(), 4);
    assert_eq!(poisoned.facts["sanitized_ips"], json!(["104.18.7.192"]));

    assert!(
        h.runtime
            .dns
            .insert_cache(
                "api.openai.com",
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                DnsUpstreamRoute::OverseasSecure,
                60,
            )
            .is_err()
    );
    h.runtime
        .dns
        .insert_cache(
            "www.baidu.com",
            IpAddr::V4(Ipv4Addr::new(110, 242, 68, 66)),
            DnsUpstreamRoute::ChinaDirect,
            60,
        )
        .unwrap();
    h.runtime
        .dns
        .insert_cache(
            "api.openai.com",
            IpAddr::V4(Ipv4Addr::new(104, 18, 7, 192)),
            DnsUpstreamRoute::OverseasSecure,
            60,
        )
        .unwrap();

    let stats = dns_cache_stats(&link).await;
    assert_eq!(stats.code, ResponseCode::Ok, "{stats:?}");
    assert_eq!(stats.facts["entries"], json!(2));
    assert_eq!(stats.facts["max_entries"], json!(2048));
    assert!(stats.facts["poison_blocked"].as_u64().unwrap() >= 5);
    assert_eq!(
        stats.facts["magic_dns_circles"],
        json!(["personal", "work"])
    );

    let flush_dom = dns_flush_cache(
        &link,
        &DnsFlushCacheParams {
            domain: Some("www.baidu.com".into()),
            circle_id: None,
        },
    )
    .await;
    assert_eq!(flush_dom.code, ResponseCode::Ok);
    assert_eq!(flush_dom.facts["flushed_count"], json!(1));
    assert_eq!(flush_dom.facts["remaining_entries"], json!(1));

    let flush_all = dns_flush_cache(&link, &DnsFlushCacheParams::default()).await;
    assert_eq!(flush_all.code, ResponseCode::Ok);
    assert_eq!(flush_all.facts["flushed_count"], json!(1));
    assert_eq!(flush_all.facts["remaining_entries"], json!(0));

    for (m, p) in [
        ("dns.cache_stats", json!({ "bad": 1 })),
        ("dns.flush_cache", json!({ "bad": 1 })),
        (
            "dns.explain_split",
            json!({ "domain": "example.com", "bad": 1 }),
        ),
    ] {
        assert_eq!(
            client.call(m, p).await.code,
            ResponseCode::InvalidArgument,
            "{m}"
        );
    }
    for (m, p) in [
        ("dns.cache_stats", json!({ "trust": "untrusted_external" })),
        ("dns.flush_cache", json!({ "trust": "untrusted_external" })),
        (
            "dns.explain_split",
            json!({ "domain": "example.com", "trust": "untrusted_external" }),
        ),
        (
            "dns.flush_cache",
            json!({ "domain": work_fqdn, "circle_id": "personal" }),
        ),
    ] {
        assert_eq!(
            client.call(m, p).await.code,
            ResponseCode::Unauthorized,
            "{m}"
        );
    }

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
