//! Value types and predicates for Wave 90A Surge-grade live flow diagnosis & timeline.

use serde::Serialize;

/// Latency threshold (ms) above which a flow or exit is classified as `slow` / `slow_exit`.
pub const SLOW_FLOW_THRESHOLD_MS: u64 = 500;

/// Normalize an optional millisecond duration, strictly forbidding fake `0 ms` values.
#[inline]
pub const fn non_zero_ms(v: Option<u64>) -> Option<u64> {
    match v {
        Some(ms) if ms > 0 => Some(ms),
        _ => None,
    }
}

/// Grouping dimension for `conn.timeline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineGroupBy {
    App,
    Process,
    Domain,
    #[default]
    None,
}

impl TimelineGroupBy {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "app" => Some(Self::App),
            "process" => Some(Self::Process),
            "domain" => Some(Self::Domain),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Process => "process",
            Self::Domain => "domain",
            Self::None => "none",
        }
    }
}

/// Filter selector for `conn.timeline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineFilter {
    #[default]
    All,
    Slow,
    Blocked,
    Proxy,
    Direct,
}

impl TimelineFilter {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "slow" => Some(Self::Slow),
            "blocked" => Some(Self::Blocked),
            "proxy" => Some(Self::Proxy),
            "direct" => Some(Self::Direct),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Slow => "slow",
            Self::Blocked => "blocked",
            Self::Proxy => "proxy",
            Self::Direct => "direct",
        }
    }
}

/// Actionable diagnosis verdict returned by `conn.diagnose`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowVerdict {
    Ok,
    SlowExit,
    Blocked,
    DnsSplitMismatch,
    TimeoutOrRst,
}

impl FlowVerdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::SlowExit => "slow_exit",
            Self::Blocked => "blocked",
            Self::DnsSplitMismatch => "dns_split_mismatch",
            Self::TimeoutOrRst => "timeout_or_rst",
        }
    }
}

/// Match kind for zero-YAML one-click rules (`conn.diagnose.suggested_rule` / `conn.quick_rule`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickRuleMatchKind {
    Domain,
    Process,
    App,
}

impl QuickRuleMatchKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "domain" => Some(Self::Domain),
            "process" => Some(Self::Process),
            "app" => Some(Self::App),
            _ => None,
        }
    }
}

/// Action for zero-YAML one-click rules (`conn.diagnose.suggested_rule` / `conn.quick_rule`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickRuleAction {
    Direct,
    Proxy,
    Block,
    Exit,
}

impl QuickRuleAction {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "direct" => Some(Self::Direct),
            "proxy" => Some(Self::Proxy),
            "block" => Some(Self::Block),
            "exit" => Some(Self::Exit),
            _ => None,
        }
    }
}

/// Zero-YAML rule suggestion returned by `conn.diagnose` and accepted by `conn.quick_rule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SuggestedQuickRule {
    pub match_kind: QuickRuleMatchKind,
    pub pattern: String,
    pub action: QuickRuleAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outbound: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_child_processes: Option<bool>,
}

/// Measured per-stage connection timings (every `Some` value is guaranteed `>= 1 ms`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FlowTimings {
    pub dns_ms: Option<u64>,
    pub connect_ms: Option<u64>,
    pub tls_ms: Option<u64>,
    pub ttfb_ms: Option<u64>,
    pub rtt_ms: Option<u64>,
}

impl FlowTimings {
    pub const fn sanitized(self) -> Self {
        Self {
            dns_ms: non_zero_ms(self.dns_ms),
            connect_ms: non_zero_ms(self.connect_ms),
            tls_ms: non_zero_ms(self.tls_ms),
            ttfb_ms: non_zero_ms(self.ttfb_ms),
            rtt_ms: non_zero_ms(self.rtt_ms),
        }
    }

    pub const fn primary_latency_ms(self) -> Option<u64> {
        let s = self.sanitized();
        if s.ttfb_ms.is_some() {
            s.ttfb_ms
        } else if s.rtt_ms.is_some() {
            s.rtt_ms
        } else {
            s.connect_ms
        }
    }

    pub const fn is_slow(self) -> bool {
        let s = self.sanitized();
        matches!(s.ttfb_ms, Some(v) if v >= SLOW_FLOW_THRESHOLD_MS)
            || matches!(s.rtt_ms, Some(v) if v >= SLOW_FLOW_THRESHOLD_MS)
            || matches!(s.connect_ms, Some(v) if v >= SLOW_FLOW_THRESHOLD_MS)
    }
}

pub fn is_blocked_flow(outbound: &str, status: Option<&str>) -> bool {
    let o = outbound.trim();
    o.eq_ignore_ascii_case("block")
        || o.eq_ignore_ascii_case("reject")
        || status.is_some_and(|s| s.eq_ignore_ascii_case("blocked"))
}

pub fn is_direct_outbound(outbound: &str) -> bool {
    outbound.trim().eq_ignore_ascii_case("direct")
}

pub fn is_timeout_or_rst(status: Option<&str>, close_reason: Option<&str>) -> bool {
    let check = |raw: &str| {
        let lc = raw.to_ascii_lowercase();
        lc.contains("timeout")
            || lc.contains("rst")
            || lc.contains("reset")
            || lc.contains("dpi")
            || lc.contains("unreachable")
    };
    status.is_some_and(check) || close_reason.is_some_and(check)
}
