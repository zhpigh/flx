//! Pure split-DNS routing classifier, `.flx` MagicDNS circle-isolation evaluator,
//! and overseas anti-poisoning answer-IP sanitizer for Wave 73 `dns.explain_split`.

use std::net::IpAddr;

use flx_core::{DnsAnomalyKind, DnsUpstreamRoute, GuardrailError};
use flx_mesh::MAGIC_DNS_TLD;
use serde::Serialize;
use serde_json::Value;

use crate::runtime::DaemonRuntime;
use crate::tunnel::guard::contains_control_or_invisible;

const MAX_EXPLAIN_ANSWER_IPS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct BlockedAnswerIp {
    pub ip: String,
    pub reason: &'static str,
}

pub(crate) struct SplitRouteDecision {
    pub route: &'static str,
    pub reason: String,
    pub target_circle_id: Option<String>,
    pub magic_dns_allowed: bool,
    pub resolved_ip: Option<String>,
    pub matched_service_pack: Option<String>,
    pub upstreams: Vec<String>,
}

impl SplitRouteDecision {
    fn magic(
        reason: impl Into<String>,
        target_circle_id: Option<String>,
        allowed: bool,
        resolved_ip: Option<String>,
    ) -> Self {
        Self {
            route: "magic_dns",
            reason: reason.into(),
            target_circle_id,
            magic_dns_allowed: allowed,
            resolved_ip,
            matched_service_pack: None,
            upstreams: Vec::new(),
        }
    }
}

pub(crate) fn parse_answer_ips(p: &Value) -> Result<Vec<IpAddr>, GuardrailError> {
    let Some(val) = p.get("answer_ips").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let arr = val.as_array().ok_or_else(|| {
        GuardrailError::invalid_argument("answer_ips", "answer_ips must be an array of IP strings")
    })?;
    if arr.len() > MAX_EXPLAIN_ANSWER_IPS {
        return Err(GuardrailError::invalid_argument(
            "answer_ips",
            &format!("answer_ips exceeds max length {MAX_EXPLAIN_ANSWER_IPS}"),
        ));
    }
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let raw = item.as_str().ok_or_else(|| {
            GuardrailError::invalid_argument("answer_ips", "each answer_ip must be a string")
        })?;
        if contains_control_or_invisible(raw) {
            return Err(GuardrailError::invalid_argument(
                "answer_ips",
                "answer_ip contains forbidden control or invisible characters",
            ));
        }
        let ip = raw.trim().parse::<IpAddr>().map_err(|_| {
            GuardrailError::invalid_argument("answer_ips", &format!("invalid IP '{raw}'"))
        })?;
        out.push(ip);
    }
    Ok(out)
}

fn anomaly_label(kind: DnsAnomalyKind) -> &'static str {
    match kind {
        DnsAnomalyKind::FakeIpLoopback => "fake_ip_loopback",
        DnsAnomalyKind::PoisonedAnswer => "poisoned_bogon_private_or_nat64",
        DnsAnomalyKind::UpstreamTimeout => "upstream_timeout",
    }
}

pub(crate) fn sanitize_answer_ips(
    rt: &DaemonRuntime,
    route: &str,
    answer_ips: Vec<IpAddr>,
) -> (Vec<BlockedAnswerIp>, Vec<String>) {
    let mut blocked = Vec::new();
    let mut sanitized = Vec::new();
    let check_public = route == "overseas_encrypted_dns";
    let check_fakeip_only = route == "cn_direct_dns";
    for ip in answer_ips {
        let anomaly = if check_public {
            rt.dns.inspect_answer_ip(ip, true)
        } else if check_fakeip_only {
            rt.dns.inspect_answer_ip(ip, false)
        } else {
            None
        };
        if let Some(kind) = anomaly {
            blocked.push(BlockedAnswerIp {
                ip: ip.to_string(),
                reason: anomaly_label(kind),
            });
        } else {
            sanitized.push(ip.to_string());
        }
    }
    if !blocked.is_empty() {
        rt.dns.record_poison_blocked(blocked.len() as u64);
    }
    (blocked, sanitized)
}

pub(crate) async fn classify_split_route(
    rt: &DaemonRuntime,
    canonical: &str,
    effective_circle: &str,
) -> SplitRouteDecision {
    let dot_tld = format!(".{MAGIC_DNS_TLD}");
    if canonical == MAGIC_DNS_TLD || canonical.ends_with(&dot_tld) {
        return explain_flx_magic_dns(rt, canonical, effective_circle).await;
    }
    if canonical == "flx.mesh" || canonical.ends_with(".flx.mesh") {
        let ip = rt
            .dns
            .lookup_private_record(canonical)
            .map(|(a, _)| a.to_string());
        return SplitRouteDecision::magic(
            "matched_flx_mesh_private_suffix",
            None,
            ip.is_some(),
            ip,
        );
    }
    let mode = rt.cp_status().await.mode;
    let (mut up_route, mut matched_pack) = rt.dns.classify_domain_for_mode(canonical, mode);
    let mut geosite_cn_hit = false;
    if mode == flx_core::RoutingMode::Rule
        && up_route == DnsUpstreamRoute::OverseasSecure
        && matched_pack.is_none()
        && rt
            .wave18
            .geo_pack
            .snapshot()
            .lookup_domain(canonical)
            .is_some_and(|tag| tag.eq_ignore_ascii_case("CN"))
    {
        up_route = DnsUpstreamRoute::ChinaDirect;
        matched_pack = Some("geosite_cn");
        geosite_cn_hit = true;
    }
    let upstreams = rt.dns.effective_upstreams(up_route);
    let (route, reason) = match up_route {
        DnsUpstreamRoute::ChinaDirect => (
            "cn_direct_dns",
            if mode == flx_core::RoutingMode::Direct {
                "direct_mode_local_dns".to_string()
            } else if geosite_cn_hit {
                "matched_geosite_cn".to_string()
            } else {
                match matched_pack {
                    Some("sensitive_direct") => "matched_sensitive_direct_pack".to_string(),
                    Some("china_direct") => "matched_china_direct_pack".to_string(),
                    _ => "matched_china_direct_rule".to_string(),
                }
            },
        ),
        DnsUpstreamRoute::BypassLoopback => {
            ("local_bypass", "loopback_or_private_bypass".to_string())
        }
        DnsUpstreamRoute::LocalPrivate => ("magic_dns", "local_private_dns".to_string()),
        DnsUpstreamRoute::OverseasSecure => (
            "overseas_encrypted_dns",
            if mode == flx_core::RoutingMode::Global {
                "global_mode_overseas_encrypted_dns".to_string()
            } else {
                matched_pack.map_or_else(
                    || "default_overseas_encrypted_dns".to_string(),
                    |pk| format!("matched_overseas_pack:{pk}"),
                )
            },
        ),
    };
    SplitRouteDecision {
        route,
        reason,
        target_circle_id: None,
        magic_dns_allowed: route == "magic_dns",
        resolved_ip: None,
        matched_service_pack: matched_pack.map(str::to_string),
        upstreams,
    }
}

async fn explain_flx_magic_dns(
    rt: &DaemonRuntime,
    canonical: &str,
    effective_circle: &str,
) -> SplitRouteDecision {
    let circles = rt.wave31.circles.read().await;
    let Some(src_circle) = circles.get_circle(effective_circle) else {
        return SplitRouteDecision::magic("unknown_circle", None, false, None);
    };
    if !src_circle.enabled {
        return SplitRouteDecision::magic(
            "circle_disabled",
            Some(effective_circle.to_string()),
            false,
            None,
        );
    }
    let Some(without_tld) = canonical.strip_suffix(&format!(".{MAGIC_DNS_TLD}")) else {
        return SplitRouteDecision::magic("invalid_magic_dns_name", None, false, None);
    };
    let parts: Vec<&str> = without_tld.split('.').collect();
    match parts.as_slice() {
        [_device, target_cid] if *target_cid != effective_circle => SplitRouteDecision::magic(
            "cross_circle_magic_dns_denied",
            Some((*target_cid).to_string()),
            false,
            None,
        ),
        [device, target_cid] => {
            let ip = src_circle
                .peers
                .iter()
                .find(|p| p.device_slug == *device && p.online)
                .map(|p| p.virtual_ip.to_string());
            let reason = if ip.is_some() {
                "magic_dns_same_circle_peer"
            } else {
                "magic_dns_peer_not_found_or_offline"
            };
            SplitRouteDecision::magic(reason, Some((*target_cid).to_string()), ip.is_some(), ip)
        }
        [device] => {
            let ip = src_circle
                .peers
                .iter()
                .find(|p| p.device_slug == *device && p.online)
                .map(|p| p.virtual_ip.to_string());
            let reason = if ip.is_some() {
                "magic_dns_circle_device"
            } else {
                "magic_dns_peer_not_found_or_offline"
            };
            SplitRouteDecision::magic(reason, Some(effective_circle.to_string()), ip.is_some(), ip)
        }
        _ => SplitRouteDecision::magic("invalid_magic_dns_name", None, false, None),
    }
}
