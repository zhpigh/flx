//! Wave 90A Surge-grade live flow diagnosis evaluator.
//!
//! Pure, deterministic, zero-I/O evaluation combining connection telemetry, routing rules,
//! split-DNS classification, node health/latency, and auto-evolve state.

pub use super::flow_diag_types::{
    FlowTimings, FlowVerdict, QuickRuleAction, QuickRuleMatchKind, SLOW_FLOW_THRESHOLD_MS,
    SuggestedQuickRule, TimelineFilter, TimelineGroupBy, is_blocked_flow, is_direct_outbound,
    is_timeout_or_rst, non_zero_ms,
};

/// Input bundle for pure flow diagnosis.
#[derive(Debug)]
pub struct FlowDiagInput<'a> {
    pub host: &'a str,
    pub process_name: Option<&'a str>,
    pub app_name: Option<&'a str>,
    pub prefer_process_rule: bool,
    pub matched_rule: Option<&'a str>,
    pub current_outbound: &'a str,
    pub flow_status: Option<&'a str>,
    pub close_reason: Option<&'a str>,
    pub timings: FlowTimings,
    pub node_latency_ms: Option<u64>,
    pub node_failed_or_timeout: bool,
    pub fail_closed: bool,
    pub dns_split_route: &'a str,
    pub magic_dns_allowed: bool,
    pub auto_evolve_rst_or_dpi: bool,
    pub best_alt_exit: Option<&'a str>,
    pub best_alt_latency_ms: Option<u64>,
    pub best_proxy_exit: Option<&'a str>,
}

/// Structured diagnosis output produced by [`diagnose_flow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowDiagResult {
    pub verdict: FlowVerdict,
    pub reason: String,
    pub latency_ms: Option<u64>,
    pub suggested_rule: Option<SuggestedQuickRule>,
}

fn build_rule(
    inp: &FlowDiagInput<'_>,
    action: QuickRuleAction,
    outbound: Option<&str>,
) -> Option<SuggestedQuickRule> {
    let (match_kind, pattern, include_child_processes) = if (inp.prefer_process_rule
        || inp.host.is_empty())
        && (inp.process_name.is_some() || inp.app_name.is_some())
    {
        if let Some(proc_name) = inp.process_name {
            (
                QuickRuleMatchKind::Process,
                proc_name.to_string(),
                Some(true),
            )
        } else {
            (
                QuickRuleMatchKind::App,
                inp.app_name.unwrap_or_default().to_string(),
                Some(true),
            )
        }
    } else if !inp.host.is_empty() {
        (QuickRuleMatchKind::Domain, inp.host.to_string(), None)
    } else {
        return None;
    };
    Some(SuggestedQuickRule {
        match_kind,
        pattern,
        action,
        outbound: outbound.map(str::to_string),
        include_child_processes,
    })
}

fn suggest_proxy_or_exit(
    inp: &FlowDiagInput<'_>,
    preferred: Option<&str>,
) -> Option<SuggestedQuickRule> {
    match preferred.or(inp.best_proxy_exit) {
        Some(node) if !node.is_empty() && !is_direct_outbound(node) => {
            build_rule(inp, QuickRuleAction::Exit, Some(node))
        }
        _ => build_rule(inp, QuickRuleAction::Proxy, None),
    }
}

/// Diagnose a live or hypothetical flow into a Surge-grade verdict + zero-YAML quick-rule action.
#[inline(never)]
pub fn diagnose_flow(inp: &FlowDiagInput<'_>) -> FlowDiagResult {
    let timings = inp.timings.sanitized();
    let node_lat = non_zero_ms(inp.node_latency_ms);
    let latency_ms = timings.primary_latency_ms().or(node_lat);
    let out = inp.current_outbound;
    let rule_lbl = inp.matched_rule.unwrap_or("default");

    if is_timeout_or_rst(inp.flow_status, inp.close_reason)
        || inp.node_failed_or_timeout
        || inp.auto_evolve_rst_or_dpi
    {
        let alt = inp.best_alt_exit.filter(|a| *a != out);
        let reason = match alt {
            Some(a) => format!(
                "Exit '{out}' experienced timeout/RST or health failure; switch to healthy exit '{a}'."
            ),
            None => format!(
                "Exit '{out}' experienced timeout/RST or health failure; switch to another proxy exit."
            ),
        };
        return FlowDiagResult {
            verdict: FlowVerdict::TimeoutOrRst,
            reason,
            latency_ms,
            suggested_rule: suggest_proxy_or_exit(inp, alt),
        };
    }

    if is_blocked_flow(out, inp.flow_status) || inp.fail_closed {
        let suggested = if inp.dns_split_route == "cn_direct_dns" {
            build_rule(inp, QuickRuleAction::Direct, None)
        } else {
            suggest_proxy_or_exit(inp, inp.best_proxy_exit)
        };
        let reason = if inp.fail_closed {
            format!("Outbound policy '{out}' failed closed (rule: {rule_lbl}).")
        } else {
            format!("Traffic blocked by rule '{rule_lbl}' (outbound: {out}).")
        };
        return FlowDiagResult {
            verdict: FlowVerdict::Blocked,
            reason,
            latency_ms,
            suggested_rule: suggested,
        };
    }

    if inp.dns_split_route == "cn_direct_dns" && !is_direct_outbound(out) {
        return FlowDiagResult {
            verdict: FlowVerdict::DnsSplitMismatch,
            reason: format!(
                "Split-DNS classified '{}' as domestic (cn_direct_dns), but flow routes via proxy '{out}'.",
                inp.host
            ),
            latency_ms,
            suggested_rule: build_rule(inp, QuickRuleAction::Direct, None),
        };
    }
    if inp.dns_split_route == "overseas_encrypted_dns" && is_direct_outbound(out) {
        return FlowDiagResult {
            verdict: FlowVerdict::DnsSplitMismatch,
            reason: format!(
                "Split-DNS classified '{}' as overseas (overseas_encrypted_dns), but flow routes direct.",
                inp.host
            ),
            latency_ms,
            suggested_rule: suggest_proxy_or_exit(inp, inp.best_proxy_exit),
        };
    }
    if inp.dns_split_route == "magic_dns" && !inp.magic_dns_allowed {
        return FlowDiagResult {
            verdict: FlowVerdict::DnsSplitMismatch,
            reason: format!(
                "MagicDNS resolution denied or peer offline for '{}'.",
                inp.host
            ),
            latency_ms,
            suggested_rule: None,
        };
    }

    if timings.is_slow() || latency_ms.is_some_and(|ms| ms >= SLOW_FLOW_THRESHOLD_MS) {
        let ms = latency_ms.unwrap_or(SLOW_FLOW_THRESHOLD_MS);
        let alt = inp.best_alt_exit.filter(|a| *a != out);
        let alt_lat = non_zero_ms(inp.best_alt_latency_ms);
        let reason = match (alt, alt_lat) {
            (Some(a), Some(ams)) => format!(
                "High latency ({ms} ms >= {SLOW_FLOW_THRESHOLD_MS} ms) on '{out}'; faster exit '{a}' ({ams} ms) available."
            ),
            (Some(a), None) => format!(
                "High latency ({ms} ms >= {SLOW_FLOW_THRESHOLD_MS} ms) on '{out}'; try exit '{a}'."
            ),
            _ => format!("High latency ({ms} ms >= {SLOW_FLOW_THRESHOLD_MS} ms) on '{out}'."),
        };
        let suggested = if alt.is_some() {
            suggest_proxy_or_exit(inp, alt)
        } else if inp.dns_split_route == "cn_direct_dns" && !is_direct_outbound(out) {
            build_rule(inp, QuickRuleAction::Direct, None)
        } else {
            suggest_proxy_or_exit(inp, inp.best_proxy_exit)
        };
        return FlowDiagResult {
            verdict: FlowVerdict::SlowExit,
            reason,
            latency_ms,
            suggested_rule: suggested,
        };
    }

    FlowDiagResult {
        verdict: FlowVerdict::Ok,
        reason: format!(
            "Flow healthy via '{out}' (rule: {rule_lbl}, split-dns: {}).",
            inp.dns_split_route
        ),
        latency_ms,
        suggested_rule: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input<'a>() -> FlowDiagInput<'a> {
        FlowDiagInput {
            host: "api.example.com",
            process_name: Some("curl"),
            app_name: Some("Terminal"),
            prefer_process_rule: false,
            matched_rule: Some("default"),
            current_outbound: "hk-edge",
            flow_status: Some("active"),
            close_reason: None,
            timings: FlowTimings::default(),
            node_latency_ms: None,
            node_failed_or_timeout: false,
            fail_closed: false,
            dns_split_route: "overseas_encrypted_dns",
            magic_dns_allowed: false,
            auto_evolve_rst_or_dpi: false,
            best_alt_exit: Some("jp-fast"),
            best_alt_latency_ms: Some(32),
            best_proxy_exit: Some("jp-fast"),
        }
    }

    #[test]
    fn never_returns_fake_zero_ms_and_classifies_all_verdicts() {
        let mut inp = base_input();
        inp.timings.ttfb_ms = Some(0);
        inp.node_latency_ms = Some(0);
        let ok = diagnose_flow(&inp);
        assert_eq!(ok.verdict, FlowVerdict::Ok);
        assert_eq!(ok.latency_ms, None);
        assert!(ok.suggested_rule.is_none());

        inp.timings.ttfb_ms = Some(780);
        let slow = diagnose_flow(&inp);
        assert_eq!(slow.verdict, FlowVerdict::SlowExit);
        assert_eq!(slow.latency_ms, Some(780));
        assert_eq!(
            slow.suggested_rule.as_ref().unwrap().action,
            QuickRuleAction::Exit
        );
        assert_eq!(
            slow.suggested_rule.as_ref().unwrap().outbound.as_deref(),
            Some("jp-fast")
        );

        let mut blk = base_input();
        blk.current_outbound = "reject";
        blk.matched_rule = Some("rule-block-1");
        let r_blk = diagnose_flow(&blk);
        assert_eq!(r_blk.verdict, FlowVerdict::Blocked);
        assert!(r_blk.suggested_rule.is_some());

        let mut dns = base_input();
        dns.host = "qq.com";
        dns.dns_split_route = "cn_direct_dns";
        let r_dns = diagnose_flow(&dns);
        assert_eq!(r_dns.verdict, FlowVerdict::DnsSplitMismatch);
        assert_eq!(
            r_dns.suggested_rule.as_ref().unwrap().action,
            QuickRuleAction::Direct
        );

        let mut rst = base_input();
        rst.close_reason = Some("tcp_rst");
        let r_rst = diagnose_flow(&rst);
        assert_eq!(r_rst.verdict, FlowVerdict::TimeoutOrRst);
        assert_eq!(
            r_rst.suggested_rule.as_ref().unwrap().outbound.as_deref(),
            Some("jp-fast")
        );
    }
}
