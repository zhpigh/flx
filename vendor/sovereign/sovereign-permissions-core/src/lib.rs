//! `sovereign-permissions-core`: thin zero-UI shared foundation for `sovereign.permissions.v1`
//! across all 6 sovereign apps (`ori`, `emo`, `flx`, `mgo`, `sen`, `jvs`).
//!
//! Guarantees:
//! - `#![forbid(unsafe_code)]`, zero new external dependencies.
//! - Zero cold-launch system popups: [`PrePromptPolicy::evaluate`] ALWAYS returns
//!   [`PrePromptDecision::SkipSilentDegrade`] when `is_cold_launch == true`.
//! - First-use gentle Pre-Prompt with 4-language plain-human copy (`perm.*`) and strictly
//!   allowlisted macOS System Settings deep links.
//! - Zero-restart live capability mounting via [`HotMountTracker::on_app_did_become_active`].
//! - Reusable silent preflight specs & static `tcc-guard` scanner for every app's `gate.sh`.

#![forbid(unsafe_code)]

pub mod catalog;
pub mod guard;
pub mod policy;

pub use catalog::{
    is_allowlisted_deep_link, LocalizedPermissionCopy, PermissionError, PermissionKind,
    PermissionMetadata, PermissionSnapshot, PermissionState, DEEP_LINK_ACCESSIBILITY,
    DEEP_LINK_AUTOMATION, DEEP_LINK_FULL_DISK_ACCESS, DEEP_LINK_INPUT_MONITORING,
    DEEP_LINK_MICROPHONE, DEEP_LINK_NOTIFICATIONS, DEEP_LINK_SCREEN_RECORDING,
    PERMISSIONS_PROTOCOL,
};
pub use guard::{
    scan_source_for_tcc_violations, silent_preflight_specs, tcc_guard_checklist,
    SilentPreflightSpec, TccGuardRule, TccGuardViolation, FORBIDDEN_COLD_LAUNCH_TCC_APIS,
    FORBIDDEN_PERMISSION_JARGON,
};
pub use policy::{
    DegradeReason, HotMountCapability, HotMountDiff, HotMountTracker, PrePromptDecision,
    PrePromptPolicy, PrePromptRequest,
};
