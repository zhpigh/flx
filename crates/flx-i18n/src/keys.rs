use serde::{Deserialize, Serialize};

/// Built-in compile-time guaranteed core locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Locale {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-Hans")]
    ZhHans,
}

impl Locale {
    pub const fn as_tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhHans => "zh-Hans",
        }
    }
}

/// Exhaustive catalog of backend message keys shared across core, daemon, CLI, and MCP.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessageKey {
    StatusRunning,
    StatusOffline,
    StatusModeRule,
    StatusModeGlobal,
    StatusModeDirect,
    StatusPendingConfirm,
    StatusConnected,

    DiagDnsResolve,
    DiagFakeIpMap,
    DiagRuleMatch,
    DiagOutboundSelect,
    DiagTcpProbeOk,
    DiagTcpProbeFail,
    DiagAdviceDirectOk,
    DiagAdviceBlockedByRule,
    DiagAdviceProbeTimeout,
    DiagAdviceCheckUpstream,
    ErrUnauthorized,
    ErrPinnedByAntiSelfLockout,
    ErrApprovalRequired,
    ErrRollbackTriggered,
    ErrInvalidArgument,
    ErrDaemonUnreachable,
    ErrNotFound,
    ErrConflict,
    ErrInternal,
    ErrInvalidTheme,
    ErrInvalidLocale,
    ErrSubDnsFailed,
    ErrSubFetchTimeout,
    ErrSubHttpError,
    ErrSubSsrfBlocked,
    ErrSubFetchFailed,
    AuditModeSwitchProposed,
    AuditModeSwitchConfirmed,
    AuditAutoRollback,
    AuditManualRollback,
    AuditNodeImported,
    AuditSubRemoved,
    AuditNodeSelected,
    AuditTempRuleAdded,
    AuditLeaseRevoked,
    AuditHumanPreemption,
    AuditIsolatedProxyCreated,
    AuditIsolatedProxyRevoked,
    AuditPreferencesUpdated,
    NextConfirmOrWaitRollback,
    NextUseIsolatedProxy,
    NextStartDaemon,
    NextCheckToken,
    NextVerifyInputs,
    NextInspectAudit,
    FwStatusOpen,
    FwStatusBlocked,
    FwStatusUnknown,
    FwStepOpenSettings,
    FwStepAllowApp,
    FwStepRecheck,
    FwStepOneClickConfirm,
    FwStepMobileVpnProfile,
}

impl MessageKey {
    /// Complete list of all `MessageKey` variants for exhaustive i18n gate verification.
    pub const ALL: &'static [MessageKey] = &[
        Self::StatusRunning,
        Self::StatusOffline,
        Self::StatusModeRule,
        Self::StatusModeGlobal,
        Self::StatusModeDirect,
        Self::StatusPendingConfirm,
        Self::StatusConnected,
        Self::DiagDnsResolve,
        Self::DiagFakeIpMap,
        Self::DiagRuleMatch,
        Self::DiagOutboundSelect,
        Self::DiagTcpProbeOk,
        Self::DiagTcpProbeFail,
        Self::DiagAdviceDirectOk,
        Self::DiagAdviceBlockedByRule,
        Self::DiagAdviceProbeTimeout,
        Self::DiagAdviceCheckUpstream,
        Self::ErrUnauthorized,
        Self::ErrPinnedByAntiSelfLockout,
        Self::ErrApprovalRequired,
        Self::ErrRollbackTriggered,
        Self::ErrInvalidArgument,
        Self::ErrDaemonUnreachable,
        Self::ErrNotFound,
        Self::ErrConflict,
        Self::ErrInternal,
        Self::ErrInvalidTheme,
        Self::ErrInvalidLocale,
        Self::ErrSubDnsFailed,
        Self::ErrSubFetchTimeout,
        Self::ErrSubHttpError,
        Self::ErrSubSsrfBlocked,
        Self::ErrSubFetchFailed,
        Self::AuditModeSwitchProposed,
        Self::AuditModeSwitchConfirmed,
        Self::AuditAutoRollback,
        Self::AuditManualRollback,
        Self::AuditNodeImported,
        Self::AuditSubRemoved,
        Self::AuditNodeSelected,
        Self::AuditTempRuleAdded,
        Self::AuditLeaseRevoked,
        Self::AuditHumanPreemption,
        Self::AuditIsolatedProxyCreated,
        Self::AuditIsolatedProxyRevoked,
        Self::AuditPreferencesUpdated,
        Self::NextConfirmOrWaitRollback,
        Self::NextUseIsolatedProxy,
        Self::NextStartDaemon,
        Self::NextCheckToken,
        Self::NextVerifyInputs,
        Self::NextInspectAudit,
        Self::FwStatusOpen,
        Self::FwStatusBlocked,
        Self::FwStatusUnknown,
        Self::FwStepOpenSettings,
        Self::FwStepAllowApp,
        Self::FwStepRecheck,
        Self::FwStepOneClickConfirm,
        Self::FwStepMobileVpnProfile,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StatusRunning => "status.running",
            Self::StatusOffline => "status.offline",
            Self::StatusModeRule => "status.mode.rule",
            Self::StatusModeGlobal => "status.mode.global",
            Self::StatusModeDirect => "status.mode.direct",
            Self::StatusPendingConfirm => "status.pending_confirm",
            Self::StatusConnected => "status.connected",
            Self::DiagDnsResolve => "diag.dns_resolve",
            Self::DiagFakeIpMap => "diag.fake_ip_map",
            Self::DiagRuleMatch => "diag.rule_match",
            Self::DiagOutboundSelect => "diag.outbound_select",
            Self::DiagTcpProbeOk => "diag.tcp_probe_ok",
            Self::DiagTcpProbeFail => "diag.tcp_probe_fail",
            Self::DiagAdviceDirectOk => "diag.advice.direct_ok",
            Self::DiagAdviceBlockedByRule => "diag.advice.blocked_by_rule",
            Self::DiagAdviceProbeTimeout => "diag.advice.probe_timeout",
            Self::DiagAdviceCheckUpstream => "diag.advice.check_upstream",
            Self::ErrUnauthorized => "err.unauthorized",
            Self::ErrPinnedByAntiSelfLockout => "err.pinned_by_anti_self_lockout",
            Self::ErrApprovalRequired => "err.approval_required",
            Self::ErrRollbackTriggered => "err.rollback_triggered",
            Self::ErrInvalidArgument => "err.invalid_argument",
            Self::ErrDaemonUnreachable => "err.daemon_unreachable",
            Self::ErrNotFound => "err.not_found",
            Self::ErrConflict => "err.conflict",
            Self::ErrInternal => "err.internal",
            Self::ErrInvalidTheme => "err.invalid_theme",
            Self::ErrInvalidLocale => "err.invalid_locale",
            Self::ErrSubDnsFailed => "err.sub_dns_failed",
            Self::ErrSubFetchTimeout => "err.sub_fetch_timeout",
            Self::ErrSubHttpError => "err.sub_http_error",
            Self::ErrSubSsrfBlocked => "err.sub_ssrf_blocked",
            Self::ErrSubFetchFailed => "err.sub_fetch_failed",
            Self::AuditModeSwitchProposed => "audit.mode_switch_proposed",
            Self::AuditModeSwitchConfirmed => "audit.mode_switch_confirmed",
            Self::AuditAutoRollback => "audit.auto_rollback",
            Self::AuditManualRollback => "audit.manual_rollback",
            Self::AuditNodeImported => "audit.node_imported",
            Self::AuditSubRemoved => "audit.sub_removed",
            Self::AuditNodeSelected => "audit.node_selected",
            Self::AuditTempRuleAdded => "audit.temp_rule_added",
            Self::AuditLeaseRevoked => "audit.lease_revoked",
            Self::AuditHumanPreemption => "audit.human_preemption",
            Self::AuditIsolatedProxyCreated => "audit.isolated_proxy_created",
            Self::AuditIsolatedProxyRevoked => "audit.isolated_proxy_revoked",
            Self::AuditPreferencesUpdated => "audit.preferences_updated",
            Self::NextConfirmOrWaitRollback => "next.confirm_or_wait_rollback",
            Self::NextUseIsolatedProxy => "next.use_isolated_proxy",
            Self::NextStartDaemon => "next.start_daemon",
            Self::NextCheckToken => "next.check_token",
            Self::NextVerifyInputs => "next.verify_inputs",
            Self::NextInspectAudit => "next.inspect_audit",
            Self::FwStatusOpen => "fw.status.open",
            Self::FwStatusBlocked => "fw.status.blocked",
            Self::FwStatusUnknown => "fw.status.unknown",
            Self::FwStepOpenSettings => "fw.step.open_settings",
            Self::FwStepAllowApp => "fw.step.allow_app",
            Self::FwStepRecheck => "fw.step.recheck",
            Self::FwStepOneClickConfirm => "fw.step.one_click_confirm",
            Self::FwStepMobileVpnProfile => "fw.step.mobile_vpn_profile",
        }
    }

    pub fn from_key_str(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.as_str() == s)
    }
}

impl std::fmt::Debug for MessageKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for MessageKey {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for MessageKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::from_key_str(&s).ok_or_else(|| serde::de::Error::custom("unknown MessageKey"))
    }
}
