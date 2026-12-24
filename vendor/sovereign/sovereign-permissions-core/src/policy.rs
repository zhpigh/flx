//! Zero-cold-launch Pre-Prompt state machine and `applicationDidBecomeActive:` hot-mount tracker
//! (`sovereign.permissions.v1`).

use crate::catalog::{PermissionKind, PermissionSnapshot, PermissionState};
use serde::{Deserialize, Serialize};
use sovereign_i18n_core::{translate, CoreLocale};
use std::collections::{BTreeMap, BTreeSet};

/// Why a permission request was silently degraded instead of presenting a Pre-Prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DegradeReason {
    /// Hard invariant: cold launch NEVER displays any permission popup or Pre-Prompt.
    ColdLaunchGuard,
    /// Background/automatic triggers NEVER interrupt the user; wait for explicit user click.
    NotUserInitiated,
    /// User already clicked "Not Now" / "暂不开启" earlier in this session.
    DismissedThisSession,
}

/// Input context evaluated by [`PrePromptPolicy::evaluate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrePromptRequest {
    pub kind: PermissionKind,
    /// MUST be `true` during application cold launch / startup hooks.
    pub is_cold_launch: bool,
    /// `true` ONLY when triggered directly by an explicit user click on a feature requiring `kind`.
    pub user_initiated: bool,
    pub current_state: PermissionState,
    pub locale: String,
}

impl PrePromptRequest {
    pub fn cold_launch(kind: PermissionKind, current_state: PermissionState, locale: &str) -> Self {
        Self {
            kind,
            is_cold_launch: true,
            user_initiated: false,
            current_state,
            locale: locale.to_string(),
        }
    }

    pub fn user_click(kind: PermissionKind, current_state: PermissionState, locale: &str) -> Self {
        Self {
            kind,
            is_cold_launch: false,
            user_initiated: true,
            current_state,
            locale: locale.to_string(),
        }
    }
}

/// Deterministic decision returned by [`PrePromptPolicy::evaluate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum PrePromptDecision {
    /// Permission is already granted; proceed directly without any prompt.
    AlreadyGranted { kind: PermissionKind },
    /// Silently degrade to non-privileged fallback with zero popups and zero startup stalls.
    SkipSilentDegrade {
        kind: PermissionKind,
        reason: DegradeReason,
        degraded_strategy: String,
    },
    /// Present the gentle, plain-language Pre-Prompt sheet with an allowlisted System Settings link.
    ShowGentlePrePrompt {
        kind: PermissionKind,
        title: String,
        explanation: String,
        privacy_promise: String,
        primary_label: String,
        secondary_label: String,
        deep_link: String,
    },
}

/// State machine enforcing zero cold-launch popups and gentle first-use Pre-Prompts.
#[derive(Debug, Clone, Default)]
pub struct PrePromptPolicy {
    dismissed_this_session: BTreeSet<PermissionKind>,
}

impl PrePromptPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates whether to silently degrade or show a gentle plain-language Pre-Prompt.
    ///
    /// Hard invariants:
    /// 1. When `req.is_cold_launch == true`, this ALWAYS returns [`PrePromptDecision::SkipSilentDegrade`]
    ///    regardless of `user_initiated` or `current_state` (code-level ban on cold-launch popups).
    /// 2. Only an active user click (`!is_cold_launch && user_initiated`) on an ungranted,
    ///    non-dismissed permission returns [`PrePromptDecision::ShowGentlePrePrompt`].
    pub fn evaluate(&self, req: &PrePromptRequest) -> PrePromptDecision {
        let copy = req.kind.localized_copy(&req.locale);

        // HARD INVARIANT: Cold launch NEVER prompts under any circumstances.
        if req.is_cold_launch {
            return PrePromptDecision::SkipSilentDegrade {
                kind: req.kind,
                reason: DegradeReason::ColdLaunchGuard,
                degraded_strategy: copy.degraded_strategy,
            };
        }

        if req.current_state.is_granted() {
            return PrePromptDecision::AlreadyGranted { kind: req.kind };
        }

        if !req.user_initiated {
            return PrePromptDecision::SkipSilentDegrade {
                kind: req.kind,
                reason: DegradeReason::NotUserInitiated,
                degraded_strategy: copy.degraded_strategy,
            };
        }

        if self.dismissed_this_session.contains(&req.kind) {
            return PrePromptDecision::SkipSilentDegrade {
                kind: req.kind,
                reason: DegradeReason::DismissedThisSession,
                degraded_strategy: copy.degraded_strategy,
            };
        }

        let loc_code = CoreLocale::from_tag(&req.locale).as_code();
        PrePromptDecision::ShowGentlePrePrompt {
            kind: req.kind,
            title: copy.title,
            explanation: copy.pre_prompt,
            privacy_promise: copy.privacy_promise,
            primary_label: translate(loc_code, "perm.action.open_settings").to_string(),
            secondary_label: translate(loc_code, "perm.action.not_now").to_string(),
            deep_link: copy.deep_link,
        }
    }

    /// Records that the user clicked "暂不开启" / "Not Now", suppressing repeat prompts this session.
    pub fn record_dismissal(&mut self, kind: PermissionKind) {
        self.dismissed_this_session.insert(kind);
    }

    /// Clears a prior dismissal (e.g. when the user explicitly clicks "前往开启" in Settings → Permissions).
    pub fn clear_dismissal(&mut self, kind: PermissionKind) {
        self.dismissed_this_session.remove(&kind);
    }

    pub fn is_dismissed(&self, kind: PermissionKind) -> bool {
        self.dismissed_this_session.contains(&kind)
    }
}

/// Capability binding returned when a permission transitions on `applicationDidBecomeActive:`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotMountCapability {
    pub permission: PermissionKind,
    pub capability_id: String,
    pub hot_mount_without_restart: bool,
}

/// Transition diff between two [`PermissionSnapshot`] observations.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotMountDiff {
    pub newly_granted: Vec<PermissionKind>,
    pub newly_revoked: Vec<PermissionKind>,
    pub capabilities_to_hot_mount: Vec<HotMountCapability>,
    pub capabilities_to_degrade: Vec<HotMountCapability>,
}

impl HotMountDiff {
    pub fn is_empty(&self) -> bool {
        self.newly_granted.is_empty() && self.newly_revoked.is_empty()
    }
}

/// Tracks permission snapshots across `applicationDidBecomeActive:` wakeups to hot-mount newly
/// granted capabilities with zero app restart.
#[derive(Debug, Clone, Default)]
pub struct HotMountTracker {
    bindings: BTreeMap<PermissionKind, Vec<String>>,
    previous: Option<PermissionSnapshot>,
}

impl HotMountTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an app capability (e.g. `"global_double_esc_hotkey"`) to hot-mount as soon as
    /// `permission` transitions to `Granted`.
    pub fn register_capability(
        &mut self,
        permission: PermissionKind,
        capability_id: impl Into<String>,
    ) -> &mut Self {
        let id = capability_id.into();
        let entry = self.bindings.entry(permission).or_default();
        if !entry.contains(&id) {
            entry.push(id);
        }
        self
    }

    /// Seeds the initial cold-launch snapshot (silent preflight only; does not trigger prompts).
    pub fn seed_initial_snapshot(&mut self, snapshot: PermissionSnapshot) {
        self.previous = Some(snapshot);
    }

    /// Returns the last recorded snapshot, if any.
    pub fn last_snapshot(&self) -> Option<&PermissionSnapshot> {
        self.previous.as_ref()
    }

    /// Compares `current` against the previous snapshot (typically invoked inside
    /// `applicationDidBecomeActive:`), returning newly granted capabilities to hot-mount live
    /// without restarting the app.
    pub fn on_app_did_become_active(&mut self, current: PermissionSnapshot) -> HotMountDiff {
        let diff = match &self.previous {
            Some(prev) => self.diff_snapshots(prev, &current),
            None => {
                // First observation: any already-granted permissions can mount immediately without popup.
                let baseline = PermissionSnapshot::new(0);
                self.diff_snapshots(&baseline, &current)
            }
        };
        self.previous = Some(current);
        diff
    }

    /// Pure diff computation between `before` and `after` snapshots.
    pub fn diff_snapshots(
        &self,
        before: &PermissionSnapshot,
        after: &PermissionSnapshot,
    ) -> HotMountDiff {
        let mut diff = HotMountDiff::default();
        for kind in PermissionKind::ALL {
            let was_granted = before.is_granted(kind);
            let now_granted = after.is_granted(kind);
            let meta = kind.metadata();

            if !was_granted && now_granted {
                diff.newly_granted.push(kind);
                if let Some(caps) = self.bindings.get(&kind) {
                    for cap in caps {
                        diff.capabilities_to_hot_mount.push(HotMountCapability {
                            permission: kind,
                            capability_id: cap.clone(),
                            hot_mount_without_restart: meta.hot_mount_without_restart,
                        });
                    }
                }
            } else if was_granted && !now_granted {
                diff.newly_revoked.push(kind);
                if let Some(caps) = self.bindings.get(&kind) {
                    for cap in caps {
                        diff.capabilities_to_degrade.push(HotMountCapability {
                            permission: kind,
                            capability_id: cap.clone(),
                            hot_mount_without_restart: meta.hot_mount_without_restart,
                        });
                    }
                }
            }
        }
        diff
    }
}
