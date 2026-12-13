//! Apache-2.0 traffic capture engine: Mixed inbound, selective connection invalidation,
//! system proxy snapshot/guard, TUN + L3 fast-path router, Kill Switch, and Scene auto-switcher.

pub mod killswitch;
pub mod mixed;
mod mixed_handlers;
pub mod scene;
pub mod sysproxy;
pub mod tracker;
pub mod tun;

pub use killswitch::{KillSwitch, KillSwitchDecision, KillSwitchStatus};
pub use mixed::{MixedInboundHandle, MixedInboundStatus, MixedRoutingState};
pub use scene::{
    InterfaceKind, NetworkContext, SceneManager, SceneRule, SceneStatus, SceneTransition,
};
pub use sysproxy::{
    GuardCheckResult, InMemorySysProxyDriver, OsSysProxyDriver, ProxyEndpoint, ProxySnapshot,
    SysProxyDriver, SysProxyManager,
};
pub use tracker::{ConnectionTracker, InvalidationReport, TrackedConnInfo};
pub use tun::{
    L3FastPathRouter, L3RouteDecision, L3TunnelKind, NftablesTproxyConfig, TunBackend, TunConfig,
    TunDevice, VirtualTunDevice, generate_nftables_tproxy_rules,
};
