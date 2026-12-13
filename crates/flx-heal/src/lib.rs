//! `flx-heal` — "Nothing Can Stop You Going Online" One-Click Self-Healing Engine (Apache-2.0).
//!
//! Provides:
//! - Automatic Protocol Escalation Ladder (`Direct -> UDP/QUIC -> TCP+TLS -> 443 Relay`)
//! - Captive Portal HTTP 302 detection & isolated `CaptivePortalAuth` state (Kill Switch stays armed)
//! - Happy Eyeballs v2 (RFC 8305) concurrent IPv6/IPv4 racer
//! - Automatic PMTU blackhole clamping (`1420 -> 1280`)
//! - Enterprise / campus Proxy-over-Proxy HTTP CONNECT chaining
//! - DNS pollution detection & automatic clean fallback resolution
//! - Strict End-State Truth verification (never reports healthy without real bidirectional proof)

pub mod causes;
pub mod engine;
pub mod ladder;
mod probe;

pub use causes::{
    CaptivePortalStatus, DnsHealResult, PmtuClampResult, dial_via_http_connect_proxy,
    happy_eyeballs_race, probe_captive_portal, probe_pmtu_and_clamp, resolve_with_dns_heal,
    udp_bind_addr_for,
};
pub use engine::{HealReport, HealRequest, SelfHealEngine};
pub use ladder::{
    CandidateTransport, EscalationCandidate, EscalationTier, FailureRootCause, HealState,
    ProbeAttemptRecord,
};
