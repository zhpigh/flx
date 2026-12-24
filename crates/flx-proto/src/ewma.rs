use flx_core::{ProbeLatency, VecMap};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// Configuration for EWMA latency/loss/jitter scoring and anti-flap failover hysteresis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EwmaConfig {
    /// Smoothing factor `alpha` in `(0, 1]` (higher = reacts faster to recent probes).
    pub alpha: f64,
    /// Penalty added to composite score per 100% packet/probe loss (in ms equivalent).
    pub loss_penalty_ms: f64,
    /// Weight applied to EWMA jitter when computing composite score.
    pub jitter_weight: f64,
    /// Challenger must beat current active node's score by this fraction (e.g. 0.20 = 20% better)
    /// to trigger a proactive switch while the active node is still healthy.
    pub switch_hysteresis_ratio: f64,
    /// Minimum dwell time between non-emergency switches to prevent rapid flapping.
    pub min_switch_interval_ms: u64,
    /// Immediate emergency failover once a node hits this many consecutive probe failures.
    pub max_consecutive_failures: u32,
}

impl Default for EwmaConfig {
    fn default() -> Self {
        Self {
            alpha: 0.35,
            loss_penalty_ms: 800.0,
            jitter_weight: 1.5,
            switch_hysteresis_ratio: 0.20,
            min_switch_interval_ms: 5_000,
            max_consecutive_failures: 2,
        }
    }
}

/// Real-time EWMA quality telemetry for a single outbound node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeQuality {
    pub node: String,
    pub ewma_ttfb_ms: f64,
    pub ewma_jitter_ms: f64,
    pub ewma_loss_rate: f64,
    pub consecutive_failures: u32,
    pub sample_count: u64,
    pub composite_score: Option<f64>,
    pub healthy: bool,
}

impl NodeQuality {
    fn new(node: String) -> Self {
        Self {
            node,
            ewma_ttfb_ms: 0.0,
            ewma_jitter_ms: 0.0,
            ewma_loss_rate: 0.0,
            consecutive_failures: 0,
            sample_count: 0,
            composite_score: None,
            healthy: true,
        }
    }

    fn recompute_score(&mut self, cfg: &EwmaConfig) {
        if self.sample_count == 0 {
            self.composite_score = None;
            return;
        }
        let fail_penalty = f64::from(self.consecutive_failures) * cfg.loss_penalty_ms;
        self.composite_score = Some(
            self.ewma_ttfb_ms
                + self.ewma_jitter_ms * cfg.jitter_weight
                + self.ewma_loss_rate * cfg.loss_penalty_ms
                + fail_penalty,
        );
        self.healthy = self.consecutive_failures < cfg.max_consecutive_failures;
    }
}

/// Snapshot emitted by `EwmaFailoverGroup::status()` for CLI/RPC observability.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EwmaGroupSnapshot {
    pub active_node: Option<String>,
    pub switch_count: u64,
    pub nodes: Vec<NodeQuality>,
}

/// EWMA auto-failover strategy group with TTFB, jitter, loss scoring and anti-flap hysteresis.
#[derive(Debug)]
pub struct EwmaFailoverGroup {
    config: EwmaConfig,
    nodes: VecMap<String, NodeQuality>,
    active_node: Option<String>,
    last_switch_at: Option<Instant>,
    switch_count: u64,
}

impl EwmaFailoverGroup {
    pub fn new(config: EwmaConfig, candidates: impl IntoIterator<Item = String>) -> Self {
        let mut nodes = VecMap::new();
        let mut first = None;
        for name in candidates {
            if first.is_none() {
                first = Some(name.clone());
            }
            nodes.insert(name.clone(), NodeQuality::new(name));
        }
        Self {
            config,
            nodes,
            active_node: first,
            last_switch_at: None,
            switch_count: 0,
        }
    }

    pub fn ensure_node(&mut self, name: &str) {
        if !self.nodes.contains_key(name) {
            self.nodes
                .insert(name.to_string(), NodeQuality::new(name.to_string()));
        }
        if self.active_node.is_none() {
            self.active_node = Some(name.to_string());
        }
    }

    pub fn active_node(&self) -> Option<&str> {
        self.active_node.as_deref()
    }

    pub fn switch_count(&self) -> u64 {
        self.switch_count
    }

    /// Record a successful probe with observed first-byte latency (`ttfb_ms`).
    pub fn record_success(&mut self, node: &str, ttfb_ms: f64, now: Instant) -> Option<String> {
        self.ensure_node(node);
        let alpha = self.config.alpha.clamp(0.05, 1.0);
        if let Some(q) = self.nodes.get_mut(node) {
            if q.sample_count == 0 {
                q.ewma_ttfb_ms = ttfb_ms;
                q.ewma_jitter_ms = 0.0;
                q.ewma_loss_rate = 0.0;
            } else {
                let delta = (ttfb_ms - q.ewma_ttfb_ms).abs();
                q.ewma_ttfb_ms = alpha * ttfb_ms + (1.0 - alpha) * q.ewma_ttfb_ms;
                q.ewma_jitter_ms = alpha * delta + (1.0 - alpha) * q.ewma_jitter_ms;
                q.ewma_loss_rate *= 1.0 - alpha;
            }
            q.consecutive_failures = 0;
            q.sample_count += 1;
            q.recompute_score(&self.config);
        }
        self.evaluate_switch(now)
    }

    /// Record a failed probe (timeout / connection refused / handshake failure).
    pub fn record_failure(&mut self, node: &str, now: Instant) -> Option<String> {
        self.ensure_node(node);
        let alpha = self.config.alpha.clamp(0.05, 1.0);
        if let Some(q) = self.nodes.get_mut(node) {
            q.consecutive_failures = q.consecutive_failures.saturating_add(1);
            q.ewma_loss_rate = if q.sample_count == 0 {
                1.0
            } else {
                alpha * 1.0 + (1.0 - alpha) * q.ewma_loss_rate
            };
            q.sample_count += 1;
            q.recompute_score(&self.config);
        }
        self.evaluate_switch(now)
    }

    /// Evaluate whether the active node should fail over or switch with hysteresis.
    /// Returns `Some(new_node)` if a switch occurred.
    pub fn evaluate_switch(&mut self, now: Instant) -> Option<String> {
        let best = self
            .nodes
            .values()
            .filter(|q| q.sample_count > 0 && q.healthy && q.composite_score.is_some())
            .min_by(|a, b| {
                a.composite_score
                    .unwrap_or(f64::MAX)
                    .total_cmp(&b.composite_score.unwrap_or(f64::MAX))
            })?
            .clone();
        let best_score = best.composite_score?;

        let Some(ref current_name) = self.active_node else {
            self.active_node = Some(best.node.clone());
            self.last_switch_at = Some(now);
            self.switch_count += 1;
            return Some(best.node);
        };

        if *current_name == best.node {
            return None;
        }

        let current = self.nodes.get(current_name)?;
        // Emergency failover: current node is unhealthy -> switch immediately regardless of cooldown
        if !current.healthy {
            self.active_node = Some(best.node.clone());
            self.last_switch_at = Some(now);
            self.switch_count += 1;
            return Some(best.node);
        }

        // Anti-flap guard: respect minimum dwell time + hysteresis improvement threshold
        if let Some(last) = self.last_switch_at
            && now.duration_since(last) < Duration::from_millis(self.config.min_switch_interval_ms)
        {
            return None;
        }

        let Some(current_score) = current.composite_score else {
            self.active_node = Some(best.node.clone());
            self.last_switch_at = Some(now);
            self.switch_count += 1;
            return Some(best.node);
        };
        let threshold = current_score * (1.0 - self.config.switch_hysteresis_ratio);
        if best_score < threshold {
            self.active_node = Some(best.node.clone());
            self.last_switch_at = Some(now);
            self.switch_count += 1;
            return Some(best.node);
        }
        None
    }

    /// Feed a strongly typed `ProbeLatency` measurement into the EWMA failover group.
    /// `Untested` (skipped) nodes are ignored; `ReachableMs(>= 1)` records success;
    /// `Timeout` / `Unreachable` record failure.
    pub fn record_probe_latency(
        &mut self,
        node: &str,
        latency: ProbeLatency,
        now: Instant,
    ) -> Option<String> {
        match latency {
            ProbeLatency::ReachableMs(ms) => self.record_success(node, f64::from(ms.get()), now),
            ProbeLatency::Timeout | ProbeLatency::Unreachable => self.record_failure(node, now),
            ProbeLatency::Untested => None,
        }
    }

    pub fn snapshot(&self) -> EwmaGroupSnapshot {
        EwmaGroupSnapshot {
            active_node: self.active_node.clone(),
            switch_count: self.switch_count,
            nodes: self.nodes.values().cloned().collect(),
        }
    }
}

/// Run a real TCP connect probe measuring TTFB (ms) and feed the result into `EwmaFailoverGroup`.
pub async fn probe_tcp_and_record(
    group: &mut EwmaFailoverGroup,
    node_name: &str,
    host: &str,
    port: u16,
    probe_timeout: Duration,
) -> Option<f64> {
    let started = Instant::now();
    let res = timeout(probe_timeout, TcpStream::connect((host, port))).await;
    let now = Instant::now();
    match res {
        Ok(Ok(_stream)) => {
            let ms = (started.elapsed().as_secs_f64() * 1000.0).max(1.0);
            group.record_success(node_name, ms, now);
            Some(ms)
        }
        _ => {
            group.record_failure(node_name, now);
            None
        }
    }
}
