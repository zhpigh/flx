//! Hysteresis-stabilized seamless path-switching state machine (`LanDirect` `<15ms` /
//! `P2pPunch` / `RelayFallback`) preserving session sequence numbers and zero-drop reliable
//! control frames across every transition.

use std::collections::VecDeque;

use super::types::{
    ControlFrame, PathProbeObservation, PathSwitchConfig, PathSwitchDecision, PathSwitchTelemetry,
    PathTier,
};
use super::udp::percentile_u64;
use super::wire::PathProbeError;

#[derive(Debug, Clone)]
struct TierHealth {
    available: bool,
    healthy_streak: u32,
    failure_streak: u32,
    rtt_window_us: VecDeque<u64>,
    outcome_window: VecDeque<bool>,
}

impl TierHealth {
    fn new(cap: usize) -> Self {
        Self {
            available: true,
            healthy_streak: 0,
            failure_streak: 0,
            rtt_window_us: VecDeque::with_capacity(cap.max(1)),
            outcome_window: VecDeque::with_capacity(cap.max(1)),
        }
    }

    fn record_sample(&mut self, obs: PathProbeObservation, cap: usize) {
        let cap = cap.max(1);
        if self.outcome_window.len() >= cap {
            self.outcome_window.pop_front();
        }
        let delivered = !obs.timed_out && obs.rtt_us.is_some();
        self.outcome_window.push_back(delivered);
        if delivered && let Some(rtt_us) = obs.rtt_us {
            if self.rtt_window_us.len() >= cap {
                self.rtt_window_us.pop_front();
            }
            self.rtt_window_us.push_back(rtt_us);
        }
    }
}

/// Hysteresis-stabilized path switcher with zero-drop reliable control queue.
#[derive(Debug)]
pub struct PathSwitchEngine {
    session_id: [u8; 16],
    config: PathSwitchConfig,
    active_path: PathTier,
    path_epoch: u32,
    samples_since_switch: u32,
    tiers: [TierHealth; 3],
    switches: u64,
    flaps_suppressed: u64,
    next_control_seq: u64,
    pending_control: VecDeque<ControlFrame>,
    delivered_control: u64,
}

impl PathSwitchEngine {
    pub fn new(session_id: [u8; 16], initial_path: PathTier, config: PathSwitchConfig) -> Self {
        let cap = config.max_rtt_window.max(1);
        Self {
            session_id,
            config,
            active_path: initial_path,
            path_epoch: 1,
            samples_since_switch: 0,
            tiers: [
                TierHealth::new(cap),
                TierHealth::new(cap),
                TierHealth::new(cap),
            ],
            switches: 0,
            flaps_suppressed: 0,
            next_control_seq: 1,
            pending_control: VecDeque::new(),
            delivered_control: 0,
        }
    }

    pub const fn session_id(&self) -> [u8; 16] {
        self.session_id
    }

    pub const fn active_path(&self) -> PathTier {
        self.active_path
    }

    pub const fn path_epoch(&self) -> u32 {
        self.path_epoch
    }

    pub fn set_path_available(&mut self, tier: PathTier, available: bool) {
        self.tiers[tier.index()].available = available;
        if !available {
            self.tiers[tier.index()].healthy_streak = 0;
        }
    }

    /// Proactively switch to `next` (e.g. relay keepalive during UDP socket rebind) without
    /// polluting probe statistics, clearing direct streaks so direct must re-prove itself.
    pub fn force_switch(&mut self, next: PathTier) -> PathSwitchDecision {
        self.tiers[PathTier::LanDirect.index()].healthy_streak = 0;
        self.tiers[PathTier::P2pPunch.index()].healthy_streak = 0;
        if self.active_path == next {
            return PathSwitchDecision::Steady {
                active_path: self.active_path,
            };
        }
        self.commit_switch(next)
    }

    /// Remove an expired unacknowledged control frame from the pending queue.
    pub fn expire_control(&mut self, seq: u64) -> bool {
        if let Some(pos) = self.pending_control.iter().position(|f| f.seq == seq) {
            self.pending_control.remove(pos);
            true
        } else {
            false
        }
    }

    /// Enqueue a reliable control frame; sequence number is monotonic across all path switches.
    pub fn enqueue_control(&mut self, payload: Vec<u8>) -> Result<ControlFrame, PathProbeError> {
        if self.pending_control.len() >= self.config.max_control_queue {
            return Err(PathProbeError::ControlQueueFull {
                cap: self.config.max_control_queue,
            });
        }
        let seq = self.next_control_seq;
        self.next_control_seq = self.next_control_seq.saturating_add(1);
        let frame = ControlFrame {
            seq,
            path_epoch: self.path_epoch,
            payload,
        };
        self.pending_control.push_back(frame.clone());
        Ok(frame)
    }

    /// Acknowledge a delivered control frame, removing it from the retransmit queue.
    pub fn ack_control(&mut self, seq: u64) -> bool {
        if let Some(pos) = self.pending_control.iter().position(|f| f.seq == seq) {
            self.pending_control.remove(pos);
            self.delivered_control = self.delivered_control.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Snapshot pending control frames to transmit/retransmit on the active path.
    pub fn pending_control_frames(&self) -> Vec<ControlFrame> {
        self.pending_control.iter().cloned().collect()
    }

    /// Observe one probe sample and apply hysteresis path-selection rules.
    pub fn observe(&mut self, obs: PathProbeObservation) -> PathSwitchDecision {
        let cap = self.config.max_rtt_window.max(1);
        let is_active = obs.path == self.active_path;
        let is_healthy = self.is_observation_healthy(obs);
        self.samples_since_switch = self.samples_since_switch.saturating_add(1);

        let health = &mut self.tiers[obs.path.index()];
        health.record_sample(obs, cap);
        if is_healthy {
            health.available = true;
            health.healthy_streak = health.healthy_streak.saturating_add(1);
            health.failure_streak = 0;
        } else {
            health.healthy_streak = 0;
            health.failure_streak = health.failure_streak.saturating_add(1);
        }

        // 1. Prefer LanDirect when consecutive probes satisfy <15ms RTT and <1% loss.
        if obs.path == PathTier::LanDirect && self.active_path != PathTier::LanDirect && is_healthy
        {
            let streak = self.tiers[PathTier::LanDirect.index()].healthy_streak;
            let required = self.config.lan_promote_streak.max(1);
            if streak >= required && self.samples_since_switch >= self.config.min_dwell_samples {
                return self.commit_switch(PathTier::LanDirect);
            }
            self.flaps_suppressed = self.flaps_suppressed.saturating_add(1);
            return PathSwitchDecision::SuppressedFlap {
                active_path: self.active_path,
                candidate: PathTier::LanDirect,
                streak,
                required,
            };
        }

        // 2. Promote RelayFallback -> P2pPunch after consecutive healthy P2P probes.
        if obs.path == PathTier::P2pPunch
            && self.active_path == PathTier::RelayFallback
            && is_healthy
        {
            let streak = self.tiers[PathTier::P2pPunch.index()].healthy_streak;
            let required = self.config.lan_promote_streak.max(1);
            if streak >= required && self.samples_since_switch >= self.config.min_dwell_samples {
                return self.commit_switch(PathTier::P2pPunch);
            }
            self.flaps_suppressed = self.flaps_suppressed.saturating_add(1);
            return PathSwitchDecision::SuppressedFlap {
                active_path: self.active_path,
                candidate: PathTier::P2pPunch,
                streak,
                required,
            };
        }

        // 3. Evaluate active path health with hysteresis against single-sample glitches.
        if is_active {
            if is_healthy {
                return PathSwitchDecision::Steady {
                    active_path: self.active_path,
                };
            }
            let streak = self.tiers[self.active_path.index()].failure_streak;
            let required = self.config.demote_failure_streak.max(1);
            if let Some(backup) = self.select_backup_path() {
                if streak >= required {
                    return self.commit_switch(backup);
                }
                self.flaps_suppressed = self.flaps_suppressed.saturating_add(1);
                return PathSwitchDecision::SuppressedFlap {
                    active_path: self.active_path,
                    candidate: backup,
                    streak,
                    required,
                };
            }
        }

        PathSwitchDecision::Steady {
            active_path: self.active_path,
        }
    }

    /// Snapshot current telemetry (`active_path`, `p50_rtt_ms`, `p99_rtt_ms`, `loss_rate_bps`,
    /// `switches`, `flaps_suppressed`, and control-frame continuity counters).
    pub fn telemetry(&self) -> PathSwitchTelemetry {
        let active = &self.tiers[self.active_path.index()];
        let mut rtts: Vec<u64> = active.rtt_window_us.iter().copied().collect();
        flx_core::compact_sort(&mut rtts);
        let p50_rtt_us = percentile_u64(&rtts, 50);
        let p99_rtt_us = percentile_u64(&rtts, 99);
        let total = active.outcome_window.len() as u64;
        let lost = active.outcome_window.iter().filter(|&&ok| !ok).count() as u64;
        let loss_rate_bps = lost
            .saturating_mul(10_000)
            .checked_div(total)
            .unwrap_or(0)
            .min(10_000) as u16;
        PathSwitchTelemetry {
            active_path: self.active_path,
            path_epoch: self.path_epoch,
            p50_rtt_ms: (p50_rtt_us / 1_000).min(u32::MAX as u64) as u32,
            p99_rtt_ms: (p99_rtt_us / 1_000).min(u32::MAX as u64) as u32,
            p50_rtt_us,
            p99_rtt_us,
            loss_rate_bps,
            switches: self.switches,
            flaps_suppressed: self.flaps_suppressed,
            next_control_seq: self.next_control_seq,
            pending_control_frames: self.pending_control.len(),
            delivered_control_frames: self.delivered_control,
        }
    }

    fn is_observation_healthy(&self, obs: PathProbeObservation) -> bool {
        let Some(rtt_us) = obs.rtt_us else {
            return false;
        };
        if obs.timed_out {
            return false;
        }
        match obs.path {
            PathTier::LanDirect => {
                rtt_us < self.config.lan_direct_max_rtt_us
                    && obs.loss_rate_bps < self.config.lan_direct_max_loss_bps
            }
            PathTier::P2pPunch | PathTier::RelayFallback => {
                rtt_us < self.config.degraded_rtt_us
                    && obs.loss_rate_bps < self.config.degraded_loss_bps
            }
        }
    }

    fn select_backup_path(&self) -> Option<PathTier> {
        let candidates = match self.active_path {
            PathTier::LanDirect => [PathTier::P2pPunch, PathTier::RelayFallback],
            PathTier::P2pPunch => [PathTier::RelayFallback, PathTier::LanDirect],
            PathTier::RelayFallback => [PathTier::P2pPunch, PathTier::LanDirect],
        };
        for cand in candidates {
            let h = &self.tiers[cand.index()];
            if h.available && h.failure_streak < self.config.demote_failure_streak {
                return Some(cand);
            }
        }
        None
    }

    fn commit_switch(&mut self, next: PathTier) -> PathSwitchDecision {
        let from = self.active_path;
        self.active_path = next;
        self.path_epoch = self.path_epoch.saturating_add(1);
        self.switches = self.switches.saturating_add(1);
        self.samples_since_switch = 0;
        self.tiers[from.index()].failure_streak = 0;
        self.tiers[next.index()].failure_streak = 0;
        for frame in &mut self.pending_control {
            frame.path_epoch = self.path_epoch;
        }
        PathSwitchDecision::Switched {
            from,
            to: next,
            path_epoch: self.path_epoch,
            pending_control_retransmits: self.pending_control.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hysteresis_suppresses_single_glitch_and_switches_on_sustained_loss() {
        let mut engine =
            PathSwitchEngine::new([7u8; 16], PathTier::LanDirect, PathSwitchConfig::default());
        let f1 = engine.enqueue_control(b"ctrl-1".to_vec()).unwrap();
        assert_eq!(f1.seq, 1);

        // Single glitch suppressed, then recovers -> zero switches.
        assert!(matches!(
            engine.observe(PathProbeObservation::timeout(PathTier::LanDirect)),
            PathSwitchDecision::SuppressedFlap { .. }
        ));
        assert_eq!(engine.active_path(), PathTier::LanDirect);
        assert!(matches!(
            engine.observe(PathProbeObservation::success(PathTier::LanDirect, 2_000, 0)),
            PathSwitchDecision::Steady {
                active_path: PathTier::LanDirect
            }
        ));
        assert_eq!(engine.telemetry().switches, 0);
        assert_eq!(engine.telemetry().flaps_suppressed, 1);

        // Three consecutive timeouts trigger failover to P2pPunch with control frame intact.
        engine.observe(PathProbeObservation::timeout(PathTier::LanDirect));
        engine.observe(PathProbeObservation::timeout(PathTier::LanDirect));
        let sw = engine.observe(PathProbeObservation::timeout(PathTier::LanDirect));
        assert!(matches!(
            sw,
            PathSwitchDecision::Switched {
                from: PathTier::LanDirect,
                to: PathTier::P2pPunch,
                pending_control_retransmits: 1,
                ..
            }
        ));
        assert_eq!(engine.pending_control_frames()[0].seq, 1);
        assert_eq!(engine.pending_control_frames()[0].path_epoch, 2);
        assert!(engine.ack_control(1));
        assert_eq!(engine.telemetry().delivered_control_frames, 1);
    }
}
