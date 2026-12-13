//! Pure, GUI-free single-core engine for `flx` (Apache-2.0).

pub mod config;
pub mod diagnose;
pub mod dns;
pub mod isolated_proxy;
pub mod outbound;
pub mod plane;
pub mod routing;
pub mod safety;
pub mod script;

pub use config::{
    CaptureMode, ConfigError, EffectiveTheme, OutboundNode, OutboundProtocol, Profile, RoutingMode,
    ThemeMode, ThemePreference,
};
pub use diagnose::{DiagnoseOutcome, DiagnoseReport, DiagnoseStep, diagnose_url};
pub use dns::{FakeIpPool, sniffer};
pub use isolated_proxy::{IsolatedProxyInfo, IsolatedProxyManager};
pub use outbound::{Outbound, OutboundError, TargetAddr, Transport, build_outbound};
pub use plane::{ClientPlane, MAX_UNTRUSTED_TTL_SECS, PlaneContext, QosClass, TrustLevel};
pub use routing::{
    ActiveConnection, RouteDecision, RouteQuery, RouteRule, RoutingEngine, RuleExpr,
    compute_invalidated_connections,
};
pub use safety::engine::{ChangeOutcome, ControlPlane, RoutingSnapshot};
pub use safety::{
    Actor, AntiSelfLockoutPins, AuditEntry, GuardrailError, PendingTransaction, Snapshot,
    StatusView, TempRuleLease,
};
pub use script::{
    CompiledScript, SandboxEngine, ScriptBudget, ScriptContext, ScriptDecision, ScriptError,
};
