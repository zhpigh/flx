//! Wave 90A real-time connection timeline aggregation & flow lookup over `ConnTracker`.

use flx_core::VecMap;
use flx_core::routing::flow_diag::{
    FlowVerdict, SuggestedQuickRule, TimelineFilter, TimelineGroupBy, is_blocked_flow,
    is_direct_outbound, non_zero_ms,
};
use serde::Serialize;

use crate::handlers_wave8::now_unix_ms;

use super::ConnTracker;
use super::types::{
    ConnFlowMeta, ConnOpenSpec, ConnRecord, ConnState, MAX_CONN_LIST_LIMIT, sanitize_meta_field,
    validate_conn_host, validate_network,
};

/// Aggregate counters across all tracked connections for `conn.timeline`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TimelineCounts {
    pub all: usize,
    pub slow: usize,
    pub blocked: usize,
    pub proxy: usize,
    pub direct: usize,
}

/// Compact per-connection entry returned in `conn.timeline` groups (Wave 90A/90C contract).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimelineConnView {
    pub id: String,
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    pub outbound: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tls_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttfb_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u64>,
    pub up_bytes: u64,
    pub down_bytes: u64,
}

/// Grouped slice of connections returned by `conn.timeline`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimelineGroupView {
    pub key: String,
    pub count: usize,
    pub slow_count: usize,
    pub blocked_count: usize,
    pub connections: Vec<TimelineConnView>,
}

/// Structured wire facts returned by `conn.diagnose` (Wave 90A/90C contract).
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DiagnoseFacts {
    pub state_version: u64,
    pub verdict: FlowVerdict,
    pub reason: String,
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_rule: Option<String>,
    pub current_outbound: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tls_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttfb_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_rule: Option<SuggestedQuickRule>,
}

/// Complete `conn.timeline` snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimelineSnapshot {
    pub group_by: TimelineGroupBy,
    pub filter: TimelineFilter,
    pub total: usize,
    pub counts: TimelineCounts,
    pub groups: Vec<TimelineGroupView>,
}

pub(super) fn opt_clean_meta(raw: Option<String>) -> Option<String> {
    raw.map(|s| sanitize_meta_field(&s, ""))
        .filter(|s| !s.is_empty())
}

fn record_is_slow(rec: &ConnRecord) -> bool {
    rec.timings().is_slow()
}

fn record_is_blocked(rec: &ConnRecord) -> bool {
    is_blocked_flow(&rec.outbound, Some(rec.effective_status()))
}

fn record_matches_filter(rec: &ConnRecord, filter: TimelineFilter) -> bool {
    match filter {
        TimelineFilter::All => true,
        TimelineFilter::Slow => record_is_slow(rec),
        TimelineFilter::Blocked => record_is_blocked(rec),
        TimelineFilter::Direct => !record_is_blocked(rec) && is_direct_outbound(&rec.outbound),
        TimelineFilter::Proxy => !record_is_blocked(rec) && !is_direct_outbound(&rec.outbound),
    }
}

fn group_key_for(rec: &ConnRecord, group_by: TimelineGroupBy) -> String {
    match group_by {
        TimelineGroupBy::App => rec
            .app_name
            .as_deref()
            .or(rec.process_name.as_deref())
            .unwrap_or("unknown")
            .to_string(),
        TimelineGroupBy::Process => rec
            .process_name
            .as_deref()
            .or(rec.app_name.as_deref())
            .unwrap_or("unknown")
            .to_string(),
        TimelineGroupBy::Domain => rec.host.to_ascii_lowercase(),
        TimelineGroupBy::None => "all".to_string(),
    }
}

fn to_timeline_view(rec: &ConnRecord) -> TimelineConnView {
    let t = rec.timings();
    TimelineConnView {
        id: rec.id.clone(),
        host: rec.host.clone(),
        process_name: rec.process_name.clone(),
        app_name: rec.app_name.clone(),
        outbound: rec.outbound.clone(),
        status: rec.effective_status().to_string(),
        dns_ms: t.dns_ms,
        connect_ms: t.connect_ms,
        tls_ms: t.tls_ms,
        ttfb_ms: t.ttfb_ms,
        rtt_ms: t.rtt_ms,
        up_bytes: rec.upload_bytes,
        down_bytes: rec.download_bytes,
    }
}

impl ConnTracker {
    /// Record an already-terminated flow (e.g. blocked or timeout/RST) directly into history.
    pub fn record_closed_flow(
        &self,
        spec: ConnOpenSpec,
        meta: ConnFlowMeta,
    ) -> Result<String, flx_core::GuardrailError> {
        let network = validate_network(&spec.network)?;
        let host = validate_conn_host(&spec.host)?;
        let now_ms = now_unix_ms();
        let mut st = self
            .inner
            .state
            .lock()
            .map_err(|_| flx_core::GuardrailError::conflict("conn tracker lock poisoned"))?;
        st.next_seq = st.next_seq.saturating_add(1);
        st.total_opened = st.total_opened.saturating_add(1);
        st.total_closed = st.total_closed.saturating_add(1);
        let seq = st.next_seq;
        let id = format!("conn-{seq}");
        let rec = ConnRecord {
            id: id.clone(),
            network,
            host,
            port: spec.port,
            rule_type: sanitize_meta_field(&spec.rule_type, "FINAL"),
            rule_payload: sanitize_meta_field(&spec.rule_payload, ""),
            group: opt_clean_meta(spec.group),
            outbound: sanitize_meta_field(&spec.outbound, "direct"),
            circle_id: opt_clean_meta(spec.circle_id),
            state: ConnState::Closed,
            upload_bytes: 0,
            download_bytes: 0,
            started_at_ms: now_ms,
            closed_at_ms: Some(now_ms),
            duration_ms: non_zero_ms(meta.ttfb_ms)
                .or_else(|| non_zero_ms(meta.rtt_ms))
                .or_else(|| non_zero_ms(meta.connect_ms))
                .unwrap_or(1),
            process_name: opt_clean_meta(meta.process_name),
            app_name: opt_clean_meta(meta.app_name),
            flow_status: opt_clean_meta(meta.status),
            close_reason: opt_clean_meta(meta.close_reason),
            dns_ms: non_zero_ms(meta.dns_ms),
            connect_ms: non_zero_ms(meta.connect_ms),
            tls_ms: non_zero_ms(meta.tls_ms),
            ttfb_ms: non_zero_ms(meta.ttfb_ms),
            rtt_ms: non_zero_ms(meta.rtt_ms),
        };
        st.push_history(seq, rec, self.inner.max_history);
        Ok(id)
    }

    /// Look up a single tracked connection (active or closed history) by its ID.
    pub fn find_by_id(&self, id: &str) -> Option<ConnRecord> {
        let st = self.inner.state.lock().ok()?;
        let now_ms = now_unix_ms();
        if let Some(active) = st.active.get(id) {
            return Some(active.snapshot_active(now_ms));
        }
        st.history
            .iter()
            .rev()
            .find(|(_, r)| r.id == id)
            .map(|(_, r)| r.clone())
    }

    /// Find the newest tracked connection matching optional `host` and/or `process_name`.
    pub fn find_latest_matching(
        &self,
        host: Option<&str>,
        process_name: Option<&str>,
    ) -> Option<ConnRecord> {
        let all = self.snapshot_all_desc();
        let host_lc = host.map(str::to_ascii_lowercase);
        let proc_lc = process_name.map(str::to_ascii_lowercase);
        all.into_iter().find(|r| {
            host_lc
                .as_deref()
                .is_none_or(|h| r.host.eq_ignore_ascii_case(h))
                && proc_lc.as_deref().is_none_or(|p| {
                    r.process_name
                        .as_deref()
                        .is_some_and(|rp| rp.eq_ignore_ascii_case(p))
                        || r.app_name
                            .as_deref()
                            .is_some_and(|ra| ra.eq_ignore_ascii_case(p))
                })
        })
    }

    fn snapshot_all_desc(&self) -> Vec<ConnRecord> {
        let Ok(st) = self.inner.state.lock() else {
            return Vec::new();
        };
        let now_ms = now_unix_ms();
        let mut rows: Vec<(u64, ConnRecord)> =
            Vec::with_capacity(st.active.len() + st.history.len());
        for e in st.active.values() {
            rows.push((e.seq, e.snapshot_active(now_ms)));
        }
        for (seq, rec) in &st.history {
            rows.push((*seq, rec.clone()));
        }
        flx_core::compact_sort_by(&mut rows, |a, b| b.0.cmp(&a.0));
        rows.into_iter().map(|(_, r)| r).collect()
    }

    /// Build a bounded, grouped Surge-grade connection timeline with aggregate counts.
    #[inline(never)]
    pub fn timeline(
        &self,
        group_by: TimelineGroupBy,
        filter: TimelineFilter,
        limit: usize,
    ) -> TimelineSnapshot {
        let all = self.snapshot_all_desc();
        let mut counts = TimelineCounts {
            all: all.len(),
            ..TimelineCounts::default()
        };
        let mut filtered: Vec<ConnRecord> = Vec::new();
        for rec in all {
            let slow = record_is_slow(&rec);
            let blocked = record_is_blocked(&rec);
            if slow {
                counts.slow += 1;
            }
            if blocked {
                counts.blocked += 1;
            } else if is_direct_outbound(&rec.outbound) {
                counts.direct += 1;
            } else {
                counts.proxy += 1;
            }
            if record_matches_filter(&rec, filter) {
                filtered.push(rec);
            }
        }
        let total = filtered.len();
        let capped = limit.clamp(1, MAX_CONN_LIST_LIMIT);
        let mut grouped: VecMap<String, TimelineGroupView> = VecMap::new();
        for rec in filtered.into_iter().take(capped) {
            let key = group_key_for(&rec, group_by);
            let slow = record_is_slow(&rec);
            let blocked = record_is_blocked(&rec);
            let view = to_timeline_view(&rec);
            let entry = grouped
                .entry(key.clone())
                .or_insert_with(|| TimelineGroupView {
                    key,
                    count: 0,
                    slow_count: 0,
                    blocked_count: 0,
                    connections: Vec::new(),
                });
            entry.count += 1;
            if slow {
                entry.slow_count += 1;
            }
            if blocked {
                entry.blocked_count += 1;
            }
            entry.connections.push(view);
        }
        let mut groups: Vec<TimelineGroupView> = grouped.into_iter().map(|(_, g)| g).collect();
        flx_core::compact_sort_by(&mut groups, |a, b| {
            b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key))
        });
        TimelineSnapshot {
            group_by,
            filter,
            total,
            counts,
            groups,
        }
    }
}
