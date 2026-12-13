use std::sync::{Arc, RwLock};

use flx_core::{AntiSelfLockoutPins, RouteQuery};
use serde::{Deserialize, Serialize};

/// Decision returned by `KillSwitch::check_query`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum KillSwitchDecision {
    Allow,
    AllowPinned { matched: String },
    Block { reason: String },
}

/// Read-only snapshot of Kill Switch status for CLI / daemon RPC observability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillSwitchStatus {
    pub armed: bool,
    pub tunnel_healthy: bool,
    pub blocking_active: bool,
    pub blocked_attempts: u64,
    pub pinned_bypasses: u64,
}

#[derive(Debug)]
struct InnerState {
    armed: bool,
    tunnel_healthy: bool,
    blocked_attempts: u64,
    pinned_bypasses: u64,
    pins: AntiSelfLockoutPins,
}

/// Fail-closed leak-prevention state machine.
///
/// When `armed && !tunnel_healthy`, all non-pinned traffic is dropped immediately,
/// while loopback, local control-plane UDS, and Anti-Self-Lockout pinned LLM API
/// endpoints are ALWAYS permitted so neither human nor AI agent is locked out.
#[derive(Debug, Clone)]
pub struct KillSwitch {
    inner: Arc<RwLock<InnerState>>,
}

impl Default for KillSwitch {
    fn default() -> Self {
        Self::new(true, true)
    }
}

impl KillSwitch {
    pub fn new(armed: bool, tunnel_healthy: bool) -> Self {
        Self {
            inner: Arc::new(RwLock::new(InnerState {
                armed,
                tunnel_healthy,
                blocked_attempts: 0,
                pinned_bypasses: 0,
                pins: AntiSelfLockoutPins::default(),
            })),
        }
    }

    pub fn set_armed(&self, armed: bool) {
        if let Ok(mut st) = self.inner.write() {
            st.armed = armed;
        }
    }

    pub fn set_tunnel_healthy(&self, healthy: bool) {
        if let Ok(mut st) = self.inner.write() {
            st.tunnel_healthy = healthy;
        }
    }

    pub fn is_blocking(&self) -> bool {
        self.inner
            .read()
            .map(|st| st.armed && !st.tunnel_healthy)
            .unwrap_or(false)
    }

    /// Evaluate whether a traffic query is permitted under the current Kill Switch state.
    pub fn check_query(&self, query: &RouteQuery) -> KillSwitchDecision {
        let Ok(mut st) = self.inner.write() else {
            return KillSwitchDecision::Allow;
        };
        if !st.armed || st.tunnel_healthy {
            return KillSwitchDecision::Allow;
        }
        if st.pins.is_pinned_query(query) {
            st.pinned_bypasses += 1;
            let matched = query
                .domain
                .clone()
                .or_else(|| query.ip.map(|ip| ip.to_string()))
                .unwrap_or_else(|| "pinned".to_string());
            return KillSwitchDecision::AllowPinned { matched };
        }
        st.blocked_attempts += 1;
        KillSwitchDecision::Block {
            reason: "kill_switch_tunnel_down".to_string(),
        }
    }

    pub fn status(&self) -> KillSwitchStatus {
        match self.inner.read() {
            Ok(st) => KillSwitchStatus {
                armed: st.armed,
                tunnel_healthy: st.tunnel_healthy,
                blocking_active: st.armed && !st.tunnel_healthy,
                blocked_attempts: st.blocked_attempts,
                pinned_bypasses: st.pinned_bypasses,
            },
            Err(_) => KillSwitchStatus {
                armed: false,
                tunnel_healthy: true,
                blocking_active: false,
                blocked_attempts: 0,
                pinned_bypasses: 0,
            },
        }
    }
}
