pub mod prober;

use std::net::IpAddr;
use std::time::{Duration, Instant};

use flx_i18n::{LocaleCatalog, LocalizedMessage, MessageKey, params};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

use crate::config::uri::split_host_port;
use crate::config::{OutboundNode, OutboundProtocol, RoutingMode};
use crate::dns::FakeIpPool;
use crate::host::contains_forbidden_host_char;
use crate::outbound::{DialerRegistry, OutboundError, TargetAddr, build_outbound};
use crate::routing::{RouteQuery, RoutingEngine};

pub use prober::{
    DEFAULT_PROBE_CONCURRENCY, DEFAULT_PROBE_TIMEOUT_MS, MAX_PROBE_CONCURRENCY,
    MAX_PROBE_TIMEOUT_MS, MIN_PROBE_TIMEOUT_MS, NodeProbeResult, ProbeLatency, ResolvedProbeTarget,
    TcpLatencyProber, TcpLatencyProberConfig, apply_probe_results_to_scorer,
    classify_resolved_node_addrs, is_fake_ip, is_public_external_hostname,
    probe_preflight_skip_reason,
};

/// Structured step in a single-URL diagnostic trace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnoseStep {
    pub step_id: String,
    pub ok: bool,
    pub detail: LocalizedMessage,
}

/// Machine-stable diagnostic root-cause classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnoseOutcome {
    Healthy,
    BlockedByRule,
    ProbeTimeout,
    UpstreamError,
}

/// End-to-end single-URL diagnostic report (DNS/Fake-IP -> rule -> outbound -> TCP probe -> advice).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnoseReport {
    pub url: String,
    pub host: String,
    pub port: u16,
    pub fake_ip: Option<String>,
    pub matched_rule: String,
    pub selected_outbound: String,
    pub outbound_protocol: OutboundProtocol,
    pub outcome: DiagnoseOutcome,
    pub probe_ok: bool,
    pub latency_ms: Option<u64>,
    pub steps: Vec<DiagnoseStep>,
    pub advice: LocalizedMessage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<String>,
}

/// Parse a diagnostic target (`https://example.com/path`, `http://127.0.0.1:8080`, or `example.com:443`).
pub fn parse_diagnose_url(input: &str) -> Result<(String, u16), String> {
    if input.is_empty() {
        return Err("empty URL".to_string());
    }
    if contains_forbidden_host_char(input) {
        return Err(
            "URL contains forbidden control, whitespace, or invisible Unicode characters"
                .to_string(),
        );
    }
    let (default_port, rest) = if let Some(r) = input.strip_prefix("https://") {
        (443u16, r)
    } else if let Some(r) = input.strip_prefix("http://") {
        (80u16, r)
    } else if let Some((_, r)) = input.split_once("://") {
        (443u16, r)
    } else {
        (443u16, input)
    };

    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");

    split_host_port(authority, default_port).map_err(|e| e.to_string())
}

/// Context needed to execute a single-URL diagnosis.
#[derive(Debug)]
pub struct DiagnoseContext<'a> {
    pub mode: RoutingMode,
    pub primary_outbound: &'a str,
    pub fake_ip_enabled: bool,
    pub nodes: &'a [OutboundNode],
    pub engine: &'a RoutingEngine,
    pub catalog: &'a LocaleCatalog,
    pub locale_pref: &'a str,
    pub probe_timeout: Duration,
}

/// Execute full single-URL pipeline diagnosis with real TCP/outbound probing.
pub async fn diagnose_url(
    url: &str,
    fake_ip_pool: &mut FakeIpPool,
    ctx: &DiagnoseContext<'_>,
) -> Result<DiagnoseReport, String> {
    diagnose_url_with_registry(url, fake_ip_pool, ctx, None).await
}

/// Execute full single-URL pipeline diagnosis using an explicit `DialerRegistry` (e.g. `flx-proto`)
/// so real protocol outbounds (`anytls`, `vless`, `trojan`, `shadowsocks`, `hysteria2`, etc.)
/// execute their real handshakes instead of falling back to `DescriptorOutbound`.
pub async fn diagnose_url_with_registry(
    url: &str,
    fake_ip_pool: &mut FakeIpPool,
    ctx: &DiagnoseContext<'_>,
    registry: Option<&DialerRegistry>,
) -> Result<DiagnoseReport, String> {
    let (host, port) = parse_diagnose_url(url)?;
    let parsed_ip = host.parse::<IpAddr>().ok();
    let mut steps = Vec::new();

    // Step 1: DNS / Fake-IP mapping
    let fake_ip = if parsed_ip.is_none() && ctx.fake_ip_enabled {
        let allocated = fake_ip_pool.allocate(&host).to_string();
        let (_, msg) = ctx.catalog.render(
            ctx.locale_pref,
            MessageKey::DiagFakeIpMap,
            &params(&[("host", &host), ("fake_ip", &allocated)]),
        );
        steps.push(DiagnoseStep {
            step_id: "fake_ip_map".to_string(),
            ok: true,
            detail: msg,
        });
        Some(allocated)
    } else {
        let resolved_addr = parsed_ip
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| host.clone());
        let (_, msg) = ctx.catalog.render(
            ctx.locale_pref,
            MessageKey::DiagDnsResolve,
            &params(&[("host", &host), ("address", &resolved_addr)]),
        );
        steps.push(DiagnoseStep {
            step_id: "dns_resolve".to_string(),
            ok: true,
            detail: msg,
        });
        None
    };

    // Step 2: Rule resolution
    let query = RouteQuery::new(
        if parsed_ip.is_none() {
            Some(host.clone())
        } else {
            None
        },
        parsed_ip,
    );
    let decision = ctx.engine.resolve(ctx.mode, ctx.primary_outbound, &query);
    let (_, rule_msg) = ctx.catalog.render(
        ctx.locale_pref,
        MessageKey::DiagRuleMatch,
        &params(&[
            ("rule", &decision.matched_rule),
            ("outbound", &decision.outbound),
        ]),
    );
    steps.push(DiagnoseStep {
        step_id: "rule_match".to_string(),
        ok: true,
        detail: rule_msg,
    });

    // Step 3: Outbound selection
    let node = ctx
        .nodes
        .iter()
        .find(|n| n.name == decision.outbound)
        .cloned()
        .unwrap_or_else(|| {
            OutboundNode::new(
                decision.outbound.clone(),
                if decision.outbound == "reject" {
                    OutboundProtocol::Reject
                } else {
                    OutboundProtocol::Direct
                },
                String::new(),
                0,
                None,
                Default::default(),
            )
        });
    let outbound = match registry {
        Some(reg) => reg.build_outbound(&node),
        None => build_outbound(&node),
    };
    let (_, out_msg) = ctx.catalog.render(
        ctx.locale_pref,
        MessageKey::DiagOutboundSelect,
        &params(&[
            ("outbound", outbound.name()),
            ("protocol", outbound.protocol().as_str()),
        ]),
    );
    steps.push(DiagnoseStep {
        step_id: "outbound_select".to_string(),
        ok: true,
        detail: out_msg,
    });

    // Step 4: Live TCP / Outbound probe
    let target = match parsed_ip {
        Some(ip) => TargetAddr::Socket(std::net::SocketAddr::new(ip, port)),
        None => TargetAddr::Domain(host.clone(), port),
    };
    let target_str = target.to_host_port();
    let started = Instant::now();
    let probe_res = timeout(ctx.probe_timeout, outbound.connect(&target)).await;

    let (outcome, probe_ok, latency_ms, advice_key, advice_params, diagnostic) = match probe_res {
        Ok(Ok(_stream)) => {
            let elapsed = ProbeLatency::from_elapsed(started.elapsed())
                .millis()
                .map(u64::from)
                .unwrap_or(1);
            let elapsed_s = elapsed.to_string();
            let (_, msg) = ctx.catalog.render(
                ctx.locale_pref,
                MessageKey::DiagTcpProbeOk,
                &params(&[("target", &target_str), ("latency_ms", &elapsed_s)]),
            );
            steps.push(DiagnoseStep {
                step_id: "tcp_probe".to_string(),
                ok: true,
                detail: msg,
            });
            (
                DiagnoseOutcome::Healthy,
                true,
                Some(elapsed),
                MessageKey::DiagAdviceDirectOk,
                params(&[("outbound", outbound.name())]),
                None,
            )
        }
        Ok(Err(OutboundError::Rejected(name))) => {
            let (_, msg) = ctx.catalog.render(
                ctx.locale_pref,
                MessageKey::DiagTcpProbeFail,
                &params(&[("target", &target_str), ("outbound", &name)]),
            );
            steps.push(DiagnoseStep {
                step_id: "tcp_probe".to_string(),
                ok: false,
                detail: msg,
            });
            (
                DiagnoseOutcome::BlockedByRule,
                false,
                None,
                MessageKey::DiagAdviceBlockedByRule,
                params(&[("host", &host)]),
                Some(format!("rejected by outbound {name}")),
            )
        }
        Ok(Err(err)) => {
            let (_, msg) = ctx.catalog.render(
                ctx.locale_pref,
                MessageKey::DiagTcpProbeFail,
                &params(&[("target", &target_str), ("outbound", outbound.name())]),
            );
            steps.push(DiagnoseStep {
                step_id: "tcp_probe".to_string(),
                ok: false,
                detail: msg,
            });
            (
                DiagnoseOutcome::UpstreamError,
                false,
                None,
                MessageKey::DiagAdviceCheckUpstream,
                params(&[("outbound", outbound.name())]),
                Some(err.to_string()),
            )
        }
        Err(_) => {
            let (_, msg) = ctx.catalog.render(
                ctx.locale_pref,
                MessageKey::DiagTcpProbeFail,
                &params(&[("target", &target_str), ("outbound", outbound.name())]),
            );
            steps.push(DiagnoseStep {
                step_id: "tcp_probe".to_string(),
                ok: false,
                detail: msg,
            });
            (
                DiagnoseOutcome::ProbeTimeout,
                false,
                None,
                MessageKey::DiagAdviceProbeTimeout,
                params(&[("target", &target_str)]),
                Some(format!(
                    "timeout after {} ms",
                    ctx.probe_timeout.as_millis()
                )),
            )
        }
    };

    let (_, advice) = ctx
        .catalog
        .render(ctx.locale_pref, advice_key, &advice_params);

    Ok(DiagnoseReport {
        url: url.to_string(),
        host,
        port,
        fake_ip,
        matched_rule: decision.matched_rule,
        selected_outbound: decision.outbound,
        outbound_protocol: outbound.protocol(),
        outcome,
        probe_ok,
        latency_ms,
        steps,
        advice,
        diagnostic,
    })
}
