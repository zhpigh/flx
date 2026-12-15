//! Public / Untrusted Wi-Fi Auto-Guard policy engine (`WifiGuardPolicy`).
//!
//! Solves `tailscale#3302`:
//! - Bounded `trusted_ssids` (max 64) + `enabled` + `untrusted_action` (`auto:*`, node, or `keep_current`).
//! - Pure deterministic `evaluate()` returning `(WifiGuardEvaluation, WifiGuardTransition)`.
//! - Captive Portal anti-self-lockout: NEVER locks out or forces tunnel during portal login.
//! - RSI #06: Views/decisions are strictly `Serialize`-only; RSI #10: ephemeral runtime state is
//!   `#[serde(skip)]` and `dry_run: true` executes with zero mutation.

use serde::Serialize;

use crate::config::RoutingMode;
pub use crate::routing::wifi_guard_persist::{
    MAX_SSID_LEN, MAX_TRUSTED_SSIDS, UntrustedWifiAction, load_wifi_guard_with_recovery,
    save_wifi_guard_atomic, validate_ssid, validate_trusted_ssids,
};

/// Classification of the reported Wi-Fi environment (`Serialize`-only wire enum, RSI #06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WifiTrustState {
    Trusted,
    UntrustedPublic,
    CaptivePortalPending,
    Disconnected,
}

impl WifiTrustState {
    pub const ALL: [Self; 4] = [
        Self::Trusted,
        Self::UntrustedPublic,
        Self::CaptivePortalPending,
        Self::Disconnected,
    ];
}

/// Deterministic decision produced by `WifiGuardPolicy::evaluate` (`Serialize`-only, RSI #06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WifiGuardDecisionKind {
    Disabled,
    CaptivePortalBypass,
    ProtectUntrusted,
    RestoreTrusted,
    MaintainTrusted,
    KeepCurrent,
}

impl WifiGuardDecisionKind {
    pub const ALL: [Self; 6] = [
        Self::Disabled,
        Self::CaptivePortalBypass,
        Self::ProtectUntrusted,
        Self::RestoreTrusted,
        Self::MaintainTrusted,
        Self::KeepCurrent,
    ];
}

/// Runtime-only ephemeral state strictly excluded from disk persistence & wire ingress (RSI #10).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WifiGuardEphemeral {
    pub current_ssid: Option<String>,
    pub captive_portal: bool,
    pub guard_active: bool,
    pub saved_restore_outbound: Option<String>,
    pub saved_restore_mode: Option<RoutingMode>,
}

/// Deterministic public Wi-Fi Auto-Guard policy (`Serialize`-only, RSI #06; `#[serde(skip)]` RSI #10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct WifiGuardPolicy {
    pub enabled: bool,
    pub trusted_ssids: Vec<String>,
    #[serde(serialize_with = "serialize_untrusted_action")]
    pub untrusted_action: UntrustedWifiAction,
    #[serde(skip)]
    pub(crate) ephemeral: WifiGuardEphemeral,
}

fn serialize_untrusted_action<S>(
    action: &UntrustedWifiAction,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(action.as_wire_str())
}

/// Read-only wire snapshot of `WifiGuardPolicy` (`Serialize`-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WifiGuardPolicyView {
    pub enabled: bool,
    pub trusted_ssids: Vec<String>,
    pub untrusted_action: String,
    pub guard_active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_ssid: Option<String>,
    pub captive_portal: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_restore_outbound: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_restore_mode: Option<String>,
}

/// Pure evaluation outcome returned by `wifi.guard` / `network.wifi_status` (`Serialize`-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WifiGuardEvaluation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssid: Option<String>,
    pub trust_state: WifiTrustState,
    pub decision: WifiGuardDecisionKind,
    pub dry_run: bool,
    pub applied: bool,
    pub captive_portal_safe: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended_outbound: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_outbound: Option<String>,
    pub effective_outbound: String,
    pub effective_mode: String,
    pub reason_code: String,
}

impl WifiGuardEvaluation {
    #[allow(clippy::too_many_arguments)]
    fn build(
        ssid: Option<String>,
        trust_state: WifiTrustState,
        decision: WifiGuardDecisionKind,
        dry_run: bool,
        recommended_outbound: Option<String>,
        recommended_mode: Option<RoutingMode>,
        current_mode: RoutingMode,
        current_outbound: &str,
        reason_code: &str,
    ) -> Self {
        Self {
            ssid,
            trust_state,
            decision,
            dry_run,
            applied: false,
            captive_portal_safe: true,
            recommended_outbound,
            recommended_mode: recommended_mode.map(|m| m.as_str().to_string()),
            previous_outbound: Some(current_outbound.to_string()),
            effective_outbound: current_outbound.to_string(),
            effective_mode: current_mode.as_str().to_string(),
            reason_code: reason_code.to_string(),
        }
    }
}

/// State transition plan applied only when `dry_run == false`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiGuardTransition {
    pub next_ssid: Option<String>,
    pub next_captive_portal: bool,
    pub next_guard_active: bool,
    pub next_saved_outbound: Option<String>,
    pub next_saved_mode: Option<RoutingMode>,
    pub target_outbound: Option<String>,
    pub target_mode: Option<RoutingMode>,
}

impl WifiGuardPolicy {
    pub fn to_view(&self) -> WifiGuardPolicyView {
        WifiGuardPolicyView {
            enabled: self.enabled,
            trusted_ssids: self.trusted_ssids.clone(),
            untrusted_action: self.untrusted_action.as_wire_str().to_string(),
            guard_active: self.ephemeral.guard_active,
            current_ssid: self.ephemeral.current_ssid.clone(),
            captive_portal: self.ephemeral.captive_portal,
            saved_restore_outbound: self.ephemeral.saved_restore_outbound.clone(),
            saved_restore_mode: self
                .ephemeral
                .saved_restore_mode
                .map(|m| m.as_str().to_string()),
        }
    }

    pub fn is_trusted_ssid(&self, ssid: &str) -> bool {
        let trimmed = ssid.trim();
        !trimmed.is_empty() && self.trusted_ssids.iter().any(|s| s == trimmed)
    }

    pub fn update_config(
        &mut self,
        enabled: Option<bool>,
        trusted_ssids: Option<Vec<String>>,
        untrusted_action: Option<UntrustedWifiAction>,
    ) {
        if let Some(en) = enabled {
            self.enabled = en;
        }
        if let Some(list) = trusted_ssids {
            self.trusted_ssids = list;
        }
        if let Some(act) = untrusted_action {
            self.untrusted_action = act;
        }
    }

    /// Pure deterministic evaluation of `(ssid, captive_portal)` with zero side effects.
    pub fn evaluate(
        &self,
        ssid: Option<&str>,
        captive_portal: bool,
        current_mode: RoutingMode,
        current_outbound: &str,
        dry_run: bool,
    ) -> (WifiGuardEvaluation, WifiGuardTransition) {
        let norm_ssid = ssid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let trust_state = if captive_portal {
            WifiTrustState::CaptivePortalPending
        } else {
            match norm_ssid.as_deref() {
                None => WifiTrustState::Disconnected,
                Some(s) if self.is_trusted_ssid(s) => WifiTrustState::Trusted,
                Some(_) => WifiTrustState::UntrustedPublic,
            }
        };

        let mut tr = WifiGuardTransition {
            next_ssid: norm_ssid.clone(),
            next_captive_portal: captive_portal,
            next_guard_active: self.ephemeral.guard_active,
            next_saved_outbound: self.ephemeral.saved_restore_outbound.clone(),
            next_saved_mode: self.ephemeral.saved_restore_mode,
            target_outbound: None,
            target_mode: None,
        };

        let mk = |decision, rec_ob, rec_mode, reason| {
            WifiGuardEvaluation::build(
                norm_ssid.clone(),
                trust_state,
                decision,
                dry_run,
                rec_ob,
                rec_mode,
                current_mode,
                current_outbound,
                reason,
            )
        };

        let eval = if !self.enabled {
            mk(
                WifiGuardDecisionKind::Disabled,
                None,
                None,
                "wifi_guard_disabled",
            )
        } else if captive_portal {
            // P1-1 Anti-Self-Lockout: NEVER leave user locked in Global/Rule tunnel during
            // Captive Portal login. Switch to Direct and remember prior mode/outbound to restore.
            if current_mode != RoutingMode::Direct {
                if !self.ephemeral.guard_active {
                    tr.next_saved_outbound = Some(current_outbound.to_string());
                    tr.next_saved_mode = Some(current_mode);
                }
                tr.next_guard_active = true;
                tr.target_mode = Some(RoutingMode::Direct);
            }
            mk(
                WifiGuardDecisionKind::CaptivePortalBypass,
                Some("direct".to_string()),
                Some(RoutingMode::Direct),
                "captive_portal_login_bypass",
            )
        } else {
            match trust_state {
                WifiTrustState::Disconnected => mk(
                    WifiGuardDecisionKind::KeepCurrent,
                    None,
                    None,
                    "wifi_disconnected",
                ),
                WifiTrustState::Trusted if self.ephemeral.guard_active => {
                    let ob = self
                        .ephemeral
                        .saved_restore_outbound
                        .clone()
                        .unwrap_or_else(|| current_outbound.to_string());
                    let mode = self
                        .ephemeral
                        .saved_restore_mode
                        .unwrap_or(RoutingMode::Rule);
                    tr.next_guard_active = false;
                    tr.next_saved_outbound = None;
                    tr.next_saved_mode = None;
                    tr.target_outbound = Some(ob.clone());
                    tr.target_mode = Some(mode);
                    mk(
                        WifiGuardDecisionKind::RestoreTrusted,
                        Some(ob),
                        Some(mode),
                        "returned_to_trusted_wifi_restore",
                    )
                }
                WifiTrustState::Trusted => mk(
                    WifiGuardDecisionKind::MaintainTrusted,
                    None,
                    None,
                    "trusted_wifi_normal",
                ),
                WifiTrustState::UntrustedPublic => match &self.untrusted_action {
                    UntrustedWifiAction::KeepCurrent => {
                        if self.ephemeral.captive_portal && self.ephemeral.guard_active {
                            let ob = self
                                .ephemeral
                                .saved_restore_outbound
                                .clone()
                                .unwrap_or_else(|| current_outbound.to_string());
                            let mode = self
                                .ephemeral
                                .saved_restore_mode
                                .unwrap_or(RoutingMode::Rule);
                            tr.next_guard_active = false;
                            tr.next_saved_outbound = None;
                            tr.next_saved_mode = None;
                            tr.target_outbound = Some(ob.clone());
                            tr.target_mode = Some(mode);
                            mk(
                                WifiGuardDecisionKind::KeepCurrent,
                                Some(ob),
                                Some(mode),
                                "captive_portal_cleared_restore",
                            )
                        } else {
                            mk(
                                WifiGuardDecisionKind::KeepCurrent,
                                None,
                                None,
                                "untrusted_wifi_keep_current",
                            )
                        }
                    }
                    UntrustedWifiAction::SwitchOutbound(target) => {
                        if !self.ephemeral.guard_active {
                            tr.next_saved_outbound = Some(current_outbound.to_string());
                            tr.next_saved_mode = Some(current_mode);
                        }
                        tr.next_guard_active = true;
                        tr.target_outbound = Some(target.clone());
                        tr.target_mode = Some(RoutingMode::Rule);
                        mk(
                            WifiGuardDecisionKind::ProtectUntrusted,
                            Some(target.clone()),
                            Some(RoutingMode::Rule),
                            "untrusted_public_wifi_protect",
                        )
                    }
                },
                WifiTrustState::CaptivePortalPending => unreachable!("handled above"),
            }
        };
        (eval, tr)
    }

    pub fn commit_transition(&mut self, tr: WifiGuardTransition) {
        self.ephemeral.current_ssid = tr.next_ssid;
        self.ephemeral.captive_portal = tr.next_captive_portal;
        self.ephemeral.guard_active = tr.next_guard_active;
        self.ephemeral.saved_restore_outbound = tr.next_saved_outbound;
        self.ephemeral.saved_restore_mode = tr.next_saved_mode;
    }
}
