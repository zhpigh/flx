//! Atomic `RuleSet` hot-reload snapshot & selective connection disconnect evaluator.
//!
//! When a human or AI switches routing mode (`Rule` / `Global` / `Direct`) or hot-reloads
//! individual rules, compares each active connection's previous vs. new routing decision:
//! - Connections whose effective outbound **changed** are returned as affected (must close & re-dial).
//! - Connections whose effective outbound **did not change** are preserved uninterrupted
//!   (e.g., direct domestic video streams and downloads stay alive across rule reloads).

use std::sync::{Arc, RwLock};

use serde::Serialize;

use crate::config::{RoutingMode, is_reserved_outbound_name};
use crate::routing::{ActiveConnection, RouteDecision, RouteQuery, RouteRule, RoutingEngine};

/// Pure predicate comparing two `RouteDecision`s: returns `true` ONLY when the effective
/// target outbound changed and the connection should be closed and re-established.
///
/// Built-in reserved outbounds (`direct` / `reject`) are compared ASCII case-insensitively
/// so `"DIRECT"` vs `"direct"` never triggers spurious disconnects.
pub fn should_close_on_route_change(
    old_decision: &RouteDecision,
    new_decision: &RouteDecision,
) -> bool {
    !outbounds_equivalent(&old_decision.outbound, &new_decision.outbound)
}

fn outbounds_equivalent(lhs: &str, rhs: &str) -> bool {
    let a = lhs.trim();
    let b = rhs.trim();
    if is_reserved_outbound_name(a) && is_reserved_outbound_name(b) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// Detail of a single active connection whose route changed during a hot-reload (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionRouteChange {
    pub conn_id: String,
    pub previous_outbound: String,
    pub next_outbound: String,
    pub previous_rule: String,
    pub next_rule: String,
}

/// Selective disconnect diff returned when transitioning between two `RuleSet` snapshots (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct RouteHotReloadDiff {
    /// Active connections whose outbound changed and MUST be closed to pick up the new route.
    pub affected: Vec<ConnectionRouteChange>,
    /// Active connection IDs whose outbound is unchanged and MUST remain alive uninterrupted.
    pub preserved_conn_ids: Vec<String>,
}

impl RouteHotReloadDiff {
    /// IDs of connections that should be closed immediately.
    pub fn close_conn_ids(&self) -> Vec<String> {
        self.affected.iter().map(|c| c.conn_id.clone()).collect()
    }

    /// Returns `true` if `conn_id` is marked for disconnect in this diff.
    pub fn should_close(&self, conn_id: &str) -> bool {
        self.affected.iter().any(|c| c.conn_id == conn_id)
    }

    pub fn affected_count(&self) -> usize {
        self.affected.len()
    }

    pub fn preserved_count(&self) -> usize {
        self.preserved_conn_ids.len()
    }
}

/// Immutable compiled routing rule-set snapshot (`RoutingEngine` + `RoutingMode` + primary outbound)
/// for atomic hot-reloads and selective connection diffing.
#[derive(Debug, Clone)]
pub struct RuleSet {
    engine: Arc<RoutingEngine>,
    mode: RoutingMode,
    primary_outbound: String,
    version: u64,
}

impl RuleSet {
    pub fn new(
        engine: RoutingEngine,
        mode: RoutingMode,
        primary_outbound: impl Into<String>,
        version: u64,
    ) -> Self {
        Self {
            engine: Arc::new(engine),
            mode,
            primary_outbound: primary_outbound.into(),
            version,
        }
    }

    pub fn from_rules(
        rules: &[RouteRule],
        default_outbound: impl Into<String>,
        mode: RoutingMode,
        primary_outbound: impl Into<String>,
        version: u64,
    ) -> Self {
        Self::new(
            RoutingEngine::compile(rules, default_outbound),
            mode,
            primary_outbound,
            version,
        )
    }

    pub fn engine(&self) -> &RoutingEngine {
        &self.engine
    }

    pub const fn mode(&self) -> RoutingMode {
        self.mode
    }

    pub fn primary_outbound(&self) -> &str {
        &self.primary_outbound
    }

    pub const fn version(&self) -> u64 {
        self.version
    }

    /// Resolve a `RouteQuery` against this immutable `RuleSet` snapshot.
    pub fn resolve(&self, query: &RouteQuery) -> RouteDecision {
        self.engine
            .resolve(self.mode, &self.primary_outbound, query)
    }

    /// Produce a new snapshot with an updated `RoutingMode` (`Rule` / `Global` / `Direct`).
    pub fn with_mode(&self, mode: RoutingMode) -> Self {
        Self {
            engine: Arc::clone(&self.engine),
            mode,
            primary_outbound: self.primary_outbound.clone(),
            version: self.version.saturating_add(1),
        }
    }

    /// Produce a new snapshot with an updated primary outbound.
    pub fn with_primary_outbound(&self, primary_outbound: impl Into<String>) -> Self {
        Self {
            engine: Arc::clone(&self.engine),
            mode: self.mode,
            primary_outbound: primary_outbound.into(),
            version: self.version.saturating_add(1),
        }
    }

    /// Produce a new snapshot with freshly compiled rules while keeping mode & primary outbound.
    pub fn with_rules(&self, rules: &[RouteRule], default_outbound: impl Into<String>) -> Self {
        Self {
            engine: Arc::new(
                RoutingEngine::compile(rules, default_outbound)
                    .with_geo_pack(Arc::clone(self.engine.geo_pack())),
            ),
            mode: self.mode,
            primary_outbound: self.primary_outbound.clone(),
            version: self.version.saturating_add(1),
        }
    }

    /// Compare `self` (old snapshot) against `next` (new snapshot) over all active connections.
    pub fn diff_affected_connections(
        &self,
        next: &RuleSet,
        active: &[ActiveConnection],
    ) -> RouteHotReloadDiff {
        diff_affected_connections(self, next, active)
    }
}

/// Evaluate selective connection invalidation across a `RuleSet` hot-reload or mode switch.
///
/// For each active connection:
/// - Resolves both `old_ruleset` and `new_ruleset`.
/// - Uses `conn.current_outbound` (when non-empty) as the authoritative active outbound of the
///   live socket so connections already on the new outbound are never spuriously dropped.
/// - Marks a connection as affected ONLY when `should_close_on_route_change` returns `true`.
pub fn diff_affected_connections(
    old_ruleset: &RuleSet,
    new_ruleset: &RuleSet,
    active: &[ActiveConnection],
) -> RouteHotReloadDiff {
    let mut affected = Vec::new();
    let mut preserved_conn_ids = Vec::new();

    for conn in active {
        let old_dec = old_ruleset.resolve(&conn.query);
        let new_dec = new_ruleset.resolve(&conn.query);
        let effective_old = if conn.current_outbound.trim().is_empty() {
            old_dec
        } else {
            RouteDecision {
                outbound: conn.current_outbound.clone(),
                matched_rule: old_dec.matched_rule,
                matched_layer: old_dec.matched_layer,
            }
        };

        if should_close_on_route_change(&effective_old, &new_dec) {
            affected.push(ConnectionRouteChange {
                conn_id: conn.conn_id.clone(),
                previous_outbound: effective_old.outbound,
                next_outbound: new_dec.outbound,
                previous_rule: effective_old.matched_rule,
                next_rule: new_dec.matched_rule,
            });
        } else {
            preserved_conn_ids.push(conn.conn_id.clone());
        }
    }

    RouteHotReloadDiff {
        affected,
        preserved_conn_ids,
    }
}

/// Thread-safe atomic `RuleSet` holder supporting lock-free-style snapshot reads and atomic
/// hot-reload swaps that immediately compute the selective disconnect diff.
#[derive(Debug, Clone)]
pub struct AtomicRuleSet {
    inner: Arc<RwLock<Arc<RuleSet>>>,
}

impl AtomicRuleSet {
    pub fn new(initial: RuleSet) -> Self {
        Self {
            inner: Arc::new(RwLock::new(Arc::new(initial))),
        }
    }

    pub fn load(&self) -> Arc<RuleSet> {
        self.inner.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Atomically replace the active `RuleSet` with `next` and return `(previous, diff)`.
    pub fn swap_and_diff(
        &self,
        next: RuleSet,
        active: &[ActiveConnection],
    ) -> (Arc<RuleSet>, RouteHotReloadDiff) {
        let next_arc = Arc::new(next);
        let prev = {
            let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *guard, Arc::clone(&next_arc))
        };
        let diff = diff_affected_connections(&prev, &next_arc, active);
        (prev, diff)
    }
}
