//! Bounded sequential port-window predictor for Double Symmetric NAT hole punching.
//!
//! Uses a canonical role-separated anti-diagonal schedule:
//! - `Initiator` (`local_tag < remote_tag`) sweeps predicted remote ports forward `[start..start+W]`.
//! - `Responder` (`local_tag >= remote_tag`) sweeps predicted remote ports in reverse with
//!   parity-alternating top offsets across rounds, guaranteeing deterministic pinhole
//!   intersection in `O(W)` probes without flooding.

use flx_core::VecSet;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::nat_birthday::generate_birthday_candidate_ports;

use super::nat_types::NatStridePattern;

/// Hard upper bound on ports predicted per round (prevents UDP flooding).
pub const MAX_PREDICTED_PORTS_PER_ROUND: usize = 32;
/// Hard upper bound on punch rounds per session.
pub const MAX_PREDICTED_PUNCH_ROUNDS: usize = 12;
/// Hard global probe packet budget per session (anti-flooding guard).
pub const MAX_TOTAL_PUNCH_PROBES: usize = 192;

/// Canonical symmetric punch role derived from peer tags so both ends sweep anti-diagonally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PunchRole {
    Initiator,
    Responder,
}

impl PunchRole {
    pub fn from_peer_tags(local_tag: [u8; 8], remote_tag: [u8; 8]) -> Self {
        if local_tag < remote_tag {
            Self::Initiator
        } else {
            Self::Responder
        }
    }
}

/// Strictly bounded UDP hole-punching budget to protect routers and carriers from flooding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortPredictionBudget {
    pub window_ports: usize,
    pub max_rounds: usize,
    pub max_total_probes: usize,
    pub round_interval_ms: u64,
    pub port_range: (u16, u16),
}

impl Default for PortPredictionBudget {
    fn default() -> Self {
        Self {
            window_ports: 9,
            max_rounds: 4,
            max_total_probes: 64,
            round_interval_ms: 25,
            port_range: (1024, 65535),
        }
    }
}

impl PortPredictionBudget {
    pub fn sanitized(self) -> Self {
        let low = self.port_range.0.max(1024);
        let high = self.port_range.1.max(low);
        let window_ports = self.window_ports.clamp(1, MAX_PREDICTED_PORTS_PER_ROUND);
        let max_rounds = self.max_rounds.clamp(1, MAX_PREDICTED_PUNCH_ROUNDS);
        let max_total_probes = self.max_total_probes.clamp(1, MAX_TOTAL_PUNCH_PROBES);
        let round_interval_ms = self.round_interval_ms.clamp(10, 500);
        Self {
            window_ports,
            max_rounds,
            max_total_probes,
            round_interval_ms,
            port_range: (low, high),
        }
    }

    pub fn round_interval(&self) -> Duration {
        Duration::from_millis(self.round_interval_ms.clamp(10, 500))
    }
}

/// Observed remote NAT characteristics used to generate bounded predicted punch targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerPunchTarget {
    pub peer_ip: IpAddr,
    pub observed_base_port: u16,
    pub stride: NatStridePattern,
}

/// Stateful bounded port-window predictor emitting per-round target socket addresses.
#[derive(Debug, Clone)]
pub struct SymmetricPortPredictor {
    target: PeerPunchTarget,
    role: PunchRole,
    budget: PortPredictionBudget,
    round_index: usize,
    probes_emitted: usize,
    seed: u64,
}

impl SymmetricPortPredictor {
    pub fn new(
        target: PeerPunchTarget,
        role: PunchRole,
        budget: PortPredictionBudget,
        seed: u64,
    ) -> Self {
        Self {
            target,
            role,
            budget: budget.sanitized(),
            round_index: 0,
            probes_emitted: 0,
            seed,
        }
    }

    pub fn budget(&self) -> PortPredictionBudget {
        self.budget
    }

    pub fn probes_emitted(&self) -> usize {
        self.probes_emitted
    }

    pub fn is_exhausted(&self) -> bool {
        self.round_index >= self.budget.max_rounds
            || self.probes_emitted >= self.budget.max_total_probes
    }

    /// Generate the next round's bounded candidate `SocketAddr` list, or `None` once budget is spent.
    pub fn next_round_targets(&mut self) -> Option<Vec<SocketAddr>> {
        if self.is_exhausted() {
            return None;
        }
        let remaining = self.budget.max_total_probes - self.probes_emitted;
        let ports = compute_predicted_port_window(
            self.target.observed_base_port,
            self.target.stride,
            self.role,
            self.round_index,
            self.budget.window_ports.min(remaining),
            self.budget.port_range,
            self.seed.wrapping_add(self.round_index as u64),
        );
        self.round_index += 1;
        self.probes_emitted += ports.len();
        Some(
            ports
                .into_iter()
                .map(|p| SocketAddr::new(self.target.peer_ip, p))
                .collect(),
        )
    }
}

/// Compute a single round's predicted candidate ports for `role` and `round_index`.
pub fn compute_predicted_port_window(
    base_port: u16,
    stride: NatStridePattern,
    role: PunchRole,
    round_index: usize,
    window_ports: usize,
    port_range: (u16, u16),
    seed: u64,
) -> Vec<u16> {
    let low = i32::from(port_range.0.max(1));
    let high = i32::from(port_range.1.max(port_range.0.max(1)));
    let w = window_ports.clamp(1, MAX_PREDICTED_PORTS_PER_ROUND);

    match stride {
        NatStridePattern::Fixed => {
            let p = i32::from(base_port).clamp(low, high) as u16;
            vec![p]
        }
        NatStridePattern::Sequential { delta } => {
            let step = if delta == 0 { 1 } else { delta };
            // Advance the swept band each round; Responder flips parity on odd rounds so
            // any (a_drift, b_drift) parity mismatch intersects deterministically by Round 2.
            let round_base_step = (round_index * w) as i32;
            let mut out = Vec::with_capacity(w);
            let mut seen = VecSet::new();
            for k in 0..w {
                let offset_steps = match role {
                    PunchRole::Initiator => round_base_step + 1 + (k as i32),
                    PunchRole::Responder => {
                        let parity_shift = (round_index % 2) as i32;
                        round_base_step + (w as i32) + parity_shift - (k as i32)
                    }
                };
                let candidate = i32::from(base_port) + offset_steps * step;
                if candidate >= low && candidate <= high {
                    let port = candidate as u16;
                    if seen.insert(port) {
                        out.push(port);
                    }
                }
            }
            if out.is_empty() {
                out.push(base_port.clamp(port_range.0.max(1), port_range.1.max(1)));
            }
            out
        }
        NatStridePattern::Random => {
            generate_birthday_candidate_ports(base_port, stride, w, port_range, seed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn anti_diagonal_double_symmetric_intersects_for_even_and_odd_drift() {
        for (a_drift, b_drift) in [(1i32, 1), (2, 2), (2, 3), (3, 1)] {
            let stride_a = 2i32;
            let stride_b = 3i32;
            let base_a = 30_000i32;
            let base_b = 40_000i32;
            let budget = PortPredictionBudget {
                window_ports: 9,
                max_rounds: 3,
                max_total_probes: 36,
                round_interval_ms: 20,
                port_range: (1024, 65535),
            };
            let mut pred_a = SymmetricPortPredictor::new(
                PeerPunchTarget {
                    peer_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
                    observed_base_port: base_b as u16,
                    stride: NatStridePattern::Sequential { delta: stride_b },
                },
                PunchRole::Initiator,
                budget,
                1,
            );
            let mut pred_b = SymmetricPortPredictor::new(
                PeerPunchTarget {
                    peer_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
                    observed_base_port: base_a as u16,
                    stride: NatStridePattern::Sequential { delta: stride_a },
                },
                PunchRole::Responder,
                budget,
                2,
            );

            let mut a_pinholes: Vec<(u16, u16)> = Vec::new();
            let mut b_pinholes: Vec<(u16, u16)> = Vec::new();
            let mut a_alloc = 0i32;
            let mut b_alloc = 0i32;
            let mut matched = false;
            while let (Some(ta), Some(tb)) =
                (pred_a.next_round_targets(), pred_b.next_round_targets())
            {
                for dst in ta {
                    let src = (base_a + (a_drift + a_alloc) * stride_a) as u16;
                    a_alloc += 1;
                    a_pinholes.push((src, dst.port()));
                }
                for dst in tb {
                    let src = (base_b + (b_drift + b_alloc) * stride_b) as u16;
                    b_alloc += 1;
                    b_pinholes.push((src, dst.port()));
                }
                if a_pinholes
                    .iter()
                    .any(|&(a_src, a_dst)| b_pinholes.contains(&(a_dst, a_src)))
                {
                    matched = true;
                    break;
                }
            }
            assert!(
                matched,
                "expected anti-diagonal pinhole match for drift=({a_drift}, {b_drift})"
            );
            assert!(pred_a.probes_emitted() <= budget.max_total_probes);
            assert!(pred_b.probes_emitted() <= budget.max_total_probes);
        }
    }
}
