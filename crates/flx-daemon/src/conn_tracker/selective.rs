//! Wave 79C selective connection invalidation bridging `ConnTracker` with `flx_core::diff_affected_connections`.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::atomic::Ordering;

use flx_core::{
    ActiveConnection, RouteHotReloadDiff, RouteQuery, RuleSet, diff_affected_connections,
};

use crate::handlers_wave8::now_unix_ms;

use super::ConnTracker;

impl ConnTracker {
    /// Snapshot all currently active non-circle proxy connections as `flx_core::ActiveConnection` routing queries.
    pub fn active_routing_connections(&self) -> Vec<ActiveConnection> {
        let Ok(st) = self.inner.state.lock() else {
            return Vec::new();
        };
        st.active
            .values()
            .filter(|entry| entry.circle_id.is_none())
            .map(|entry| {
                let mut query = if let Ok(ip) = entry.host.parse::<IpAddr>() {
                    RouteQuery::new(None, Some(ip))
                } else {
                    RouteQuery::new(Some(entry.host.clone()), None)
                };
                if entry.port > 0 {
                    query.port = Some(entry.port);
                }
                let primary_app = entry
                    .process_name
                    .clone()
                    .or_else(|| entry.app_name.clone());
                let mut ancestors = Vec::new();
                if let (Some(app), Some(proc_name)) = (&entry.app_name, &entry.process_name)
                    && !app.eq_ignore_ascii_case(proc_name)
                {
                    ancestors.push(app.clone());
                }
                if primary_app.is_some() {
                    query = query.with_app(primary_app, ancestors);
                }
                ActiveConnection {
                    conn_id: entry.id.clone(),
                    query,
                    current_outbound: entry.outbound.clone(),
                }
            })
            .collect()
    }

    /// Close ONLY the active connections whose IDs appear in `ids`, firing their real cancel
    /// tokens and moving them into the bounded closed history ring.
    pub fn close_by_ids(&self, ids: &[String]) -> Vec<String> {
        if ids.is_empty() {
            return Vec::new();
        }
        let target: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let Ok(mut st) = self.inner.state.lock() else {
            return Vec::new();
        };
        let matched: Vec<String> = st
            .active
            .keys()
            .filter(|id| target.contains(id.as_str()))
            .cloned()
            .collect();
        let now_ms = now_unix_ms();
        let mut closed = Vec::with_capacity(matched.len());
        for id in matched {
            if let Some(entry) = st.active.remove(&id) {
                entry.closed_flag.store(true, Ordering::Release);
                let (seq, rec) = entry.into_closed(now_ms);
                st.total_closed = st.total_closed.saturating_add(1);
                st.push_history(seq, rec, self.inner.max_history);
                closed.push(id);
            }
        }
        closed
    }

    /// Compare `old_ruleset` vs `new_ruleset` across all active connections using Wave 79A's
    /// `diff_affected_connections` and close ONLY connections whose effective outbound changed.
    pub fn reconcile_route_diff(
        &self,
        old_ruleset: &RuleSet,
        new_ruleset: &RuleSet,
    ) -> (RouteHotReloadDiff, Vec<String>) {
        let active = self.active_routing_connections();
        let diff = diff_affected_connections(old_ruleset, new_ruleset, &active);
        let close_ids = diff.close_conn_ids();
        let closed = self.close_by_ids(&close_ids);
        (diff, closed)
    }
}
