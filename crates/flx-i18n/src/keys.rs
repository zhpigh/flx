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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MessageKey {
    #[serde(rename = "status.running")]
    StatusRunning,
    #[serde(rename = "status.offline")]
    StatusOffline,
    #[serde(rename = "status.mode.rule")]
    StatusModeRule,
    #[serde(rename = "status.mode.global")]
    StatusModeGlobal,
    #[serde(rename = "status.mode.direct")]
    StatusModeDirect,
    #[serde(rename = "status.pending_confirm")]
    StatusPendingConfirm,
    #[serde(rename = "status.connected")]
    StatusConnected,

    #[serde(rename = "diag.dns_resolve")]
    DiagDnsResolve,
    #[serde(rename = "diag.fake_ip_map")]
    DiagFakeIpMap,
    #[serde(rename = "diag.rule_match")]
    DiagRuleMatch,
    #[serde(rename = "diag.outbound_select")]
    DiagOutboundSelect,
    #[serde(rename = "diag.tcp_probe_ok")]
    DiagTcpProbeOk,
    #[serde(rename = "diag.tcp_probe_fail")]
    DiagTcpProbeFail,
    #[serde(rename = "diag.advice.direct_ok")]
    DiagAdviceDirectOk,
    #[serde(rename = "diag.advice.blocked_by_rule")]
    DiagAdviceBlockedByRule,
    #[serde(rename = "diag.advice.probe_timeout")]
    DiagAdviceProbeTimeout,
    #[serde(rename = "diag.advice.check_upstream")]
    DiagAdviceCheckUpstream,

    #[serde(rename = "err.unauthorized")]
    ErrUnauthorized,
    #[serde(rename = "err.pinned_by_anti_self_lockout")]
    ErrPinnedByAntiSelfLockout,
    #[serde(rename = "err.approval_required")]
    ErrApprovalRequired,
    #[serde(rename = "err.rollback_triggered")]
    ErrRollbackTriggered,
    #[serde(rename = "err.invalid_argument")]
    ErrInvalidArgument,
    #[serde(rename = "err.daemon_unreachable")]
    ErrDaemonUnreachable,
    #[serde(rename = "err.not_found")]
    ErrNotFound,
    #[serde(rename = "err.conflict")]
    ErrConflict,
    #[serde(rename = "err.internal")]
    ErrInternal,
    #[serde(rename = "err.invalid_theme")]
    ErrInvalidTheme,
    #[serde(rename = "err.invalid_locale")]
    ErrInvalidLocale,
    #[serde(rename = "err.sub_dns_failed")]
    ErrSubDnsFailed,
    #[serde(rename = "err.sub_fetch_timeout")]
    ErrSubFetchTimeout,
    #[serde(rename = "err.sub_http_error")]
    ErrSubHttpError,
    #[serde(rename = "err.sub_ssrf_blocked")]
    ErrSubSsrfBlocked,
    #[serde(rename = "err.sub_fetch_failed")]
    ErrSubFetchFailed,

    #[serde(rename = "audit.mode_switch_proposed")]
    AuditModeSwitchProposed,
    #[serde(rename = "audit.mode_switch_confirmed")]
    AuditModeSwitchConfirmed,
    #[serde(rename = "audit.auto_rollback")]
    AuditAutoRollback,
    #[serde(rename = "audit.manual_rollback")]
    AuditManualRollback,
    #[serde(rename = "audit.node_imported")]
    AuditNodeImported,
    #[serde(rename = "audit.sub_removed")]
    AuditSubRemoved,
    #[serde(rename = "audit.node_selected")]
    AuditNodeSelected,
    #[serde(rename = "audit.temp_rule_added")]
    AuditTempRuleAdded,
    #[serde(rename = "audit.lease_revoked")]
    AuditLeaseRevoked,
    #[serde(rename = "audit.human_preemption")]
    AuditHumanPreemption,
    #[serde(rename = "audit.isolated_proxy_created")]
    AuditIsolatedProxyCreated,
    #[serde(rename = "audit.isolated_proxy_revoked")]
    AuditIsolatedProxyRevoked,
    #[serde(rename = "audit.preferences_updated")]
    AuditPreferencesUpdated,

    #[serde(rename = "next.confirm_or_wait_rollback")]
    NextConfirmOrWaitRollback,
    #[serde(rename = "next.use_isolated_proxy")]
    NextUseIsolatedProxy,
    #[serde(rename = "next.start_daemon")]
    NextStartDaemon,
    #[serde(rename = "next.check_token")]
    NextCheckToken,
    #[serde(rename = "next.verify_inputs")]
    NextVerifyInputs,
    #[serde(rename = "next.inspect_audit")]
    NextInspectAudit,

    #[serde(rename = "fw.status.open")]
    FwStatusOpen,
    #[serde(rename = "fw.status.blocked")]
    FwStatusBlocked,
    #[serde(rename = "fw.status.unknown")]
    FwStatusUnknown,
    #[serde(rename = "fw.step.open_settings")]
    FwStepOpenSettings,
    #[serde(rename = "fw.step.allow_app")]
    FwStepAllowApp,
    #[serde(rename = "fw.step.recheck")]
    FwStepRecheck,
    #[serde(rename = "fw.step.one_click_confirm")]
    FwStepOneClickConfirm,
    #[serde(rename = "fw.step.mobile_vpn_profile")]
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
}
