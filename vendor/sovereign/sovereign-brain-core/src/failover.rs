//! Multi-Account 429 Cooldown Failover, 6-Capability Auto-Router, Budget Guardrails
//! (`~/.config/sovereign/usage.json` `0600`), and Fail-Closed Privacy Enforcement.

use crate::error::BrainError;
use crate::store::{read_file_0600, write_atomic_0600};
use crate::types::{
    epoch_now_ms, AccountSlotStatus, BrainConfig, BrainEndpoint, BrainKind, BudgetPolicy,
    Capability, ExternalAgentGuardrail, NetworkRouteMode, ProviderReasoningParams,
    ScenarioSlotKind, TaskComplexity,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sovereign_proto::{validate_no_duplicate_keys, MessageOrigin, PrivacyClass};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Default cooldown duration (seconds) when upstream 429 provides no Retry-After hint.
pub const DEFAULT_COOLDOWN_SECS: u64 = 60;

/// Maximum size of `usage.json` (256 KiB).
pub const MAX_USAGE_FILE_BYTES: u64 = 256 * 1024;

// ============================================================================
// Multi-Account 429 Cooldown Failover
// ============================================================================

/// Outcome of recording a 429 / quota limit event on an endpoint account slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FailoverAction {
    SwitchedAccountSlot {
        endpoint_id: String,
        from_slot_id: String,
        to_slot_id: String,
        cooldown_until_epoch_ms: u64,
    },
    SwitchedEndpoint {
        from_endpoint_id: String,
        to_endpoint_id: String,
        to_slot_id: Option<String>,
        cooldown_until_epoch_ms: u64,
    },
    FailoverDisabled {
        endpoint_id: String,
        slot_id: String,
        cooldown_until_epoch_ms: u64,
    },
    AllExhausted {
        endpoint_id: String,
        slot_id: String,
        cooldown_until_epoch_ms: u64,
    },
}

/// Parses a `Retry-After` integer or JSON `retry_after` / `reset_after_seconds` field.
pub fn parse_retry_after_secs(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if let Ok(n) = trimmed.parse::<u64>() {
        return Some(n.clamp(1, 86_400));
    }
    // Check JSON fields like {"retry_after": 45} or {"error":{"retry_after_seconds":120}}
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        for ptr in [
            "/retry_after",
            "/retry_after_seconds",
            "/reset_after_seconds",
            "/error/retry_after",
            "/error/retry_after_seconds",
        ] {
            if let Some(n) = val.pointer(ptr).and_then(Value::as_u64) {
                return Some(n.clamp(1, 86_400));
            }
            if let Some(f) = val.pointer(ptr).and_then(Value::as_f64) {
                if f.is_finite() && f >= 1.0 {
                    return Some((f.ceil() as u64).clamp(1, 86_400));
                }
            }
        }
    }
    // Check HTTP header line `Retry-After: 45`
    for line in trimmed.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("retry-after:") {
            if let Ok(n) = rest.trim().parse::<u64>() {
                return Some(n.clamp(1, 86_400));
            }
        }
    }
    None
}

/// Marks `(endpoint_id, slot_id)` as `Cooldown`, immediately switching to the next available
/// `AccountSlot` on the same endpoint; if all slots on that endpoint are cooled down, switches
/// to the next capable enabled endpoint (preferring local fallback if cloud options are exhausted).
pub fn record_rate_limit(
    config: &mut BrainConfig,
    endpoint_id: &str,
    slot_id: &str,
    retry_after_secs_opt: Option<u64>,
    reason: &str,
    now_epoch_ms: u64,
) -> Result<FailoverAction, BrainError> {
    let cooldown_secs = retry_after_secs_opt
        .unwrap_or(DEFAULT_COOLDOWN_SECS)
        .clamp(1, 86_400);
    let until_ms = now_epoch_ms.saturating_add(cooldown_secs.saturating_mul(1000));

    // Refresh any already-expired cooldowns first so freshly recovered slots are visible.
    refresh_expired_cooldowns(config, now_epoch_ms);

    let ep_idx = config
        .endpoints
        .iter()
        .position(|e| e.id == endpoint_id)
        .ok_or_else(|| BrainError::EndpointNotFound(endpoint_id.to_string()))?;

    let ep = &mut config.endpoints[ep_idx];
    let slot_idx = ep
        .account_slots
        .iter()
        .position(|s| s.slot_id == slot_id)
        .ok_or_else(|| {
            BrainError::InvalidArgument(format!(
                "slot {slot_id:?} not found on endpoint {endpoint_id:?}"
            ))
        })?;

    ep.account_slots[slot_idx].status = AccountSlotStatus::Cooldown {
        until_epoch_ms: until_ms,
        reason: reason.to_string(),
    };
    ep.account_slots[slot_idx].failure_count =
        ep.account_slots[slot_idx].failure_count.saturating_add(1);
    ep.account_slots[slot_idx].last_used_epoch_ms = Some(now_epoch_ms);

    if !config.quota_failover_enabled {
        config.bump_revision();
        return Ok(FailoverAction::FailoverDisabled {
            endpoint_id: endpoint_id.to_string(),
            slot_id: slot_id.to_string(),
            cooldown_until_epoch_ms: until_ms,
        });
    }

    // 1. Try switching to another available AccountSlot on the SAME endpoint!
    let next_slot_idx = ep
        .account_slots
        .iter()
        .enumerate()
        .find(|(idx, s)| *idx != slot_idx && s.is_available_at(now_epoch_ms))
        .map(|(idx, _)| idx);

    if let Some(next_idx) = next_slot_idx {
        ep.account_slots[next_idx].status = AccountSlotStatus::Active;
        let to_slot_id = ep.account_slots[next_idx].slot_id.clone();
        config.bump_revision();
        return Ok(FailoverAction::SwitchedAccountSlot {
            endpoint_id: endpoint_id.to_string(),
            from_slot_id: slot_id.to_string(),
            to_slot_id,
            cooldown_until_epoch_ms: until_ms,
        });
    }

    // 2. All slots on this endpoint are cooled down -> fall back to next capable enabled endpoint!
    let required_caps = ep.capabilities.clone();
    let fallback = config
        .endpoints
        .iter()
        .enumerate()
        .filter(|(idx, cand)| {
            *idx != ep_idx
                && cand.enabled
                && cand.kind != BrainKind::ExternalAgent
                && cand.has_available_slot(now_epoch_ms)
                && (required_caps.is_empty()
                    || required_caps.iter().any(|c| cand.has_capability(*c))
                    || cand.has_capability(Capability::Local)
                    || cand.has_capability(Capability::Chat))
        })
        .min_by(|(_, a), (_, b)| {
            let ta = a.best_measured_ttft_ms().unwrap_or(f64::INFINITY);
            let tb = b.best_measured_ttft_ms().unwrap_or(f64::INFINITY);
            // Prefer non-local fast fallback first, then local fallback, or fastest TTFT.
            ta.total_cmp(&tb).then_with(|| {
                u8::from(a.kind == BrainKind::LocalTool)
                    .cmp(&u8::from(b.kind == BrainKind::LocalTool))
            })
        })
        .map(|(_, cand)| {
            (
                cand.id.clone(),
                cand.available_slot(now_epoch_ms).map(|s| s.slot_id.clone()),
            )
        });

    config.bump_revision();
    if let Some((to_endpoint_id, to_slot_id)) = fallback {
        Ok(FailoverAction::SwitchedEndpoint {
            from_endpoint_id: endpoint_id.to_string(),
            to_endpoint_id,
            to_slot_id,
            cooldown_until_epoch_ms: until_ms,
        })
    } else {
        Ok(FailoverAction::AllExhausted {
            endpoint_id: endpoint_id.to_string(),
            slot_id: slot_id.to_string(),
            cooldown_until_epoch_ms: until_ms,
        })
    }
}

/// Refreshes all expired slot cooldowns across `config` and restores primary slot (index 0)
/// back to `Active` once its cooldown has expired. Returns the number of slots recovered.
pub fn refresh_expired_cooldowns(config: &mut BrainConfig, now_epoch_ms: u64) -> usize {
    let mut recovered = 0usize;
    for ep in &mut config.endpoints {
        let mut primary_recovered = false;
        for (idx, slot) in ep.account_slots.iter_mut().enumerate() {
            if let AccountSlotStatus::Cooldown { until_epoch_ms, .. } = slot.status {
                if now_epoch_ms >= until_epoch_ms {
                    slot.status = AccountSlotStatus::Standby;
                    recovered += 1;
                    if idx == 0 {
                        primary_recovered = true;
                    }
                }
            }
        }

        if primary_recovered && !ep.account_slots.is_empty() {
            // Restore primary slot (index 0) to Active and demote any secondary Active slot to Standby.
            for (idx, slot) in ep.account_slots.iter_mut().enumerate() {
                if idx == 0 {
                    slot.status = AccountSlotStatus::Active;
                } else if matches!(slot.status, AccountSlotStatus::Active) {
                    slot.status = AccountSlotStatus::Standby;
                }
            }
        } else if !ep.account_slots.is_empty()
            && !ep
                .account_slots
                .iter()
                .any(|s| matches!(s.status, AccountSlotStatus::Active))
        {
            // Ensure at least one available slot is marked Active.
            if let Some(first_avail) = ep
                .account_slots
                .iter_mut()
                .find(|s| s.is_available_at(now_epoch_ms))
            {
                first_avail.status = AccountSlotStatus::Active;
            }
        }
    }
    recovered
}

// ============================================================================
// BudgetLedger (`~/.config/sovereign/usage.json` `0600`)
// ============================================================================

/// Per-lease tracked usage counters.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LeaseUsage {
    pub daily_tokens: u64,
    pub monthly_tokens: u64,
    pub daily_usd: f64,
    pub monthly_usd: f64,
    pub total_requests: u64,
}

/// Persistent `0600` usage ledger backing global & per-lease budget guardrails.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BudgetUsageData {
    pub schema: String,
    pub day_key: String,
    pub month_key: String,
    pub daily_tokens: u64,
    pub monthly_tokens: u64,
    pub daily_usd: f64,
    pub monthly_usd: f64,
    #[serde(default)]
    pub lease_usage: BTreeMap<String, LeaseUsage>,
    pub updated_at_epoch_ms: u64,
}

impl BudgetUsageData {
    pub fn new_at(now_epoch_ms: u64) -> Self {
        let (day_key, month_key) = utc_day_month_keys(now_epoch_ms);
        Self {
            schema: "sovereign.usage.v1".to_string(),
            day_key,
            month_key,
            daily_tokens: 0,
            monthly_tokens: 0,
            daily_usd: 0.0,
            monthly_usd: 0.0,
            lease_usage: BTreeMap::new(),
            updated_at_epoch_ms: now_epoch_ms,
        }
    }

    pub fn rollover_if_needed(&mut self, now_epoch_ms: u64) {
        let (day_key, month_key) = utc_day_month_keys(now_epoch_ms);
        if self.day_key != day_key {
            self.day_key = day_key;
            self.daily_tokens = 0;
            self.daily_usd = 0.0;
            for lu in self.lease_usage.values_mut() {
                lu.daily_tokens = 0;
                lu.daily_usd = 0.0;
            }
        }
        if self.month_key != month_key {
            self.month_key = month_key;
            self.monthly_tokens = 0;
            self.monthly_usd = 0.0;
            for lu in self.lease_usage.values_mut() {
                lu.monthly_tokens = 0;
                lu.monthly_usd = 0.0;
            }
        }
    }
}

/// Result of checking budget caps before dispatching a cloud call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BudgetCheckResult {
    Allowed,
    HardCapReached { scope: String, reason: String },
}

/// File-backed `0600` budget ledger.
#[derive(Debug, Clone)]
pub struct BudgetLedger {
    path: Option<PathBuf>,
    data: BudgetUsageData,
}

impl BudgetLedger {
    /// Creates an in-memory ledger (never touches disk).
    pub fn in_memory(now_epoch_ms: u64) -> Self {
        Self {
            path: None,
            data: BudgetUsageData::new_at(now_epoch_ms),
        }
    }

    /// Loads `usage.json` with strict `0600` checks (initializing empty if absent).
    pub fn load(path: PathBuf) -> Result<Self, BrainError> {
        let now = epoch_now_ms();
        let data = if let Some(raw) = read_file_0600(&path, MAX_USAGE_FILE_BYTES)? {
            let text = std::str::from_utf8(&raw).map_err(|_| {
                BrainError::InvalidArgument(format!("{} is not valid UTF-8", path.display()))
            })?;
            validate_no_duplicate_keys(text)?;
            let mut parsed: BudgetUsageData =
                serde_json::from_value(serde_json::from_str::<serde_json::Value>(text)?)?;
            parsed.rollover_if_needed(now);
            parsed
        } else {
            BudgetUsageData::new_at(now)
        };
        Ok(Self {
            path: Some(path),
            data,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn data(&self) -> &BudgetUsageData {
        &self.data
    }

    pub fn save(&self) -> Result<(), BrainError> {
        let Some(ref path) = self.path else {
            return Ok(());
        };
        let val = serde_json::to_value(&self.data)?;
        let mut serialized = serde_json::to_string_pretty(&val)?;
        serialized.push('\n');
        write_atomic_0600(path, serialized.as_bytes())
    }

    pub fn reset(&mut self, now_epoch_ms: u64) -> Result<(), BrainError> {
        self.data = BudgetUsageData::new_at(now_epoch_ms);
        self.save()
    }

    /// Records token + estimated USD spend globally and (optionally) under `lease_id`.
    pub fn record_usage(
        &mut self,
        tokens: u64,
        estimated_usd: f64,
        lease_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> Result<(), BrainError> {
        self.data.rollover_if_needed(now_epoch_ms);
        let usd = if estimated_usd.is_finite() && estimated_usd > 0.0 {
            estimated_usd
        } else {
            0.0
        };
        self.data.daily_tokens = self.data.daily_tokens.saturating_add(tokens);
        self.data.monthly_tokens = self.data.monthly_tokens.saturating_add(tokens);
        self.data.daily_usd += usd;
        self.data.monthly_usd += usd;

        if let Some(lid) = lease_id.map(str::trim).filter(|s| !s.is_empty()) {
            let entry = self.data.lease_usage.entry(lid.to_string()).or_default();
            entry.daily_tokens = entry.daily_tokens.saturating_add(tokens);
            entry.monthly_tokens = entry.monthly_tokens.saturating_add(tokens);
            entry.daily_usd += usd;
            entry.monthly_usd += usd;
            entry.total_requests = entry.total_requests.saturating_add(1);
        }
        self.data.updated_at_epoch_ms = now_epoch_ms;
        self.save()
    }

    /// Evaluates global and per-lease hard caps at `now_epoch_ms`.
    pub fn check_budget(
        &self,
        policy: &BudgetPolicy,
        lease_id: Option<&str>,
        now_epoch_ms: u64,
    ) -> BudgetCheckResult {
        let mut snap = self.data.clone();
        snap.rollover_if_needed(now_epoch_ms);

        // 1. Always enforce per-lease caps even if global budget toggle is off!
        if let Some(lid) = lease_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(cap) = policy.lease_caps.get(lid) {
                if let Some(exp) = cap.expires_at_epoch_ms {
                    if now_epoch_ms >= exp {
                        return BudgetCheckResult::HardCapReached {
                            scope: format!("lease:{lid}"),
                            reason: "shared lease has expired".to_string(),
                        };
                    }
                }
                let lu = snap.lease_usage.get(lid).cloned().unwrap_or_default();
                if let Some(max_req) = cap.max_requests {
                    if lu.total_requests >= max_req {
                        return BudgetCheckResult::HardCapReached {
                            scope: format!("lease:{lid}"),
                            reason: format!(
                                "lease request cap reached ({} >= {max_req})",
                                lu.total_requests
                            ),
                        };
                    }
                }
                if let Some(d_tok) = cap.daily_token_cap {
                    if lu.daily_tokens >= d_tok {
                        return BudgetCheckResult::HardCapReached {
                            scope: format!("lease:{lid}"),
                            reason: format!(
                                "lease daily token cap reached ({} >= {d_tok})",
                                lu.daily_tokens
                            ),
                        };
                    }
                }
                if let Some(d_usd) = cap.daily_usd_cap {
                    if lu.daily_usd >= d_usd {
                        return BudgetCheckResult::HardCapReached {
                            scope: format!("lease:{lid}"),
                            reason: format!(
                                "lease daily USD cap reached (${:.4} >= ${:.4})",
                                lu.daily_usd, d_usd
                            ),
                        };
                    }
                }
                if let Some(m_usd) = cap.monthly_usd_cap {
                    if lu.monthly_usd >= m_usd {
                        return BudgetCheckResult::HardCapReached {
                            scope: format!("lease:{lid}"),
                            reason: format!(
                                "lease monthly USD cap reached (${:.4} >= ${:.4})",
                                lu.monthly_usd, m_usd
                            ),
                        };
                    }
                }
            }
        }

        if !policy.enabled {
            return BudgetCheckResult::Allowed;
        }

        if let Some(cap) = policy.daily_usd_cap {
            if snap.daily_usd >= cap {
                return BudgetCheckResult::HardCapReached {
                    scope: "global_daily_usd".to_string(),
                    reason: format!(
                        "daily USD cap reached (${:.4} >= ${:.4})",
                        snap.daily_usd, cap
                    ),
                };
            }
        }
        if let Some(cap) = policy.monthly_usd_cap {
            if snap.monthly_usd >= cap {
                return BudgetCheckResult::HardCapReached {
                    scope: "global_monthly_usd".to_string(),
                    reason: format!(
                        "monthly USD cap reached (${:.4} >= ${:.4})",
                        snap.monthly_usd, cap
                    ),
                };
            }
        }
        if let Some(cap) = policy.daily_token_cap {
            if snap.daily_tokens >= cap {
                return BudgetCheckResult::HardCapReached {
                    scope: "global_daily_tokens".to_string(),
                    reason: format!("daily token cap reached ({} >= {cap})", snap.daily_tokens),
                };
            }
        }
        if let Some(cap) = policy.monthly_token_cap {
            if snap.monthly_tokens >= cap {
                return BudgetCheckResult::HardCapReached {
                    scope: "global_monthly_tokens".to_string(),
                    reason: format!(
                        "monthly token cap reached ({} >= {cap})",
                        snap.monthly_tokens
                    ),
                };
            }
        }

        BudgetCheckResult::Allowed
    }
}

/// Pure-stdlib UTC civil date derivation (`YYYY-MM-DD`, `YYYY-MM`) from UNIX epoch ms
/// (Howard Hinnant's civil-from-days algorithm, zero external date crates!).
fn utc_day_month_keys(epoch_ms: u64) -> (String, String) {
    let days = (epoch_ms / 86_400_000) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (
        format!("{year:04}-{m:02}-{d:02}"),
        format!("{year:04}-{m:02}"),
    )
}

// ============================================================================
// BrainRouter (E-Stop -> Privacy Fail-Closed -> Budget -> Scenario -> Capability)
// ============================================================================

/// Input request to [`BrainRouter::resolve`].
#[derive(Debug, Clone)]
pub struct ResolveRequest {
    pub capability: Capability,
    pub scenario: Option<ScenarioSlotKind>,
    pub task_complexity: TaskComplexity,
    pub estop_active: bool,
    pub is_secure_field: bool,
    pub privacy_class: PrivacyClass,
    pub local_only: bool,
    pub lease_id: Option<String>,
    pub now_epoch_ms: u64,
    pub origin: MessageOrigin,
    pub raw_payload_for_guardrail: Option<String>,
}

impl ResolveRequest {
    pub fn simple(capability: Capability) -> Self {
        Self {
            capability,
            scenario: None,
            task_complexity: TaskComplexity::Standard,
            estop_active: false,
            is_secure_field: false,
            privacy_class: PrivacyClass::Standard,
            local_only: false,
            lease_id: None,
            now_epoch_ms: epoch_now_ms(),
            origin: MessageOrigin::LocalHardware,
            raw_payload_for_guardrail: None,
        }
    }
}

/// Output resolution from [`BrainRouter::resolve`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrainResolution {
    pub endpoint_id: String,
    pub display_name: String,
    pub provider: String,
    pub brand_icon_id: Option<String>,
    pub kind: BrainKind,
    pub model_id: Option<String>,
    pub slot_id: Option<String>,
    pub vault_key_ref: Option<String>,
    pub network_route: NetworkRouteMode,
    pub reasoning_params: Option<ProviderReasoningParams>,
    pub privacy_enforced_local: bool,
    pub degraded_reason: Option<String>,
    pub external_guardrail: Option<ExternalAgentGuardrail>,
    pub selected_via: String,
}

/// Core 6-capability auto-router enforcing E-Stop, Fail-Closed privacy, Budget guardrails,
/// scenario slot overrides, primary preference, and fastest measured TTFT ranking.
pub struct BrainRouter;

impl BrainRouter {
    pub fn resolve(
        config: &BrainConfig,
        ledger: &BudgetLedger,
        req: &ResolveRequest,
    ) -> Result<BrainResolution, BrainError> {
        // 1. E-Stop hard-block (ESTOP_LOCKED)
        if req.estop_active {
            return Err(BrainError::EStopLocked);
        }

        // 2. Protocol-level remote confirm guardrail check (ALWAYS forbids remote confirm:true!)
        if let Some(ref raw_payload) = req.raw_payload_for_guardrail {
            ExternalAgentGuardrail::ReadOnlyQa.validate_inbound_payload(req.origin, raw_payload)?;
        }

        // 3. Fail-Closed Privacy check:
        //    is_secure_field || Sensitive || SoulSecret || local_only || ScenarioSlotKind::PrivacyLocal
        //    -> PHYSICALLY blocks ALL CloudApi and ExternalAgent endpoints; ONLY Capability::Local allowed!
        let must_be_local = req.is_secure_field
            || matches!(
                req.privacy_class,
                PrivacyClass::Sensitive | PrivacyClass::SoulSecret
            )
            || req.local_only
            || req.scenario == Some(ScenarioSlotKind::PrivacyLocal)
            || req.capability == Capability::Local;

        // 4. Budget hard cap check (only applies when not already strictly local-only)
        let mut budget_forced_local = false;
        let mut degraded_reason: Option<String> = None;
        if !must_be_local {
            if let BudgetCheckResult::HardCapReached { scope, reason } =
                ledger.check_budget(&config.budget, req.lease_id.as_deref(), req.now_epoch_ms)
            {
                if config.budget.auto_degrade_to_local {
                    budget_forced_local = true;
                    degraded_reason = Some(format!(
                        "BUDGET_LIMIT_REACHED_DEGRADED_TO_LOCAL ({scope}: {reason})"
                    ));
                } else {
                    return Err(BrainError::BudgetLimitReached { scope, reason });
                }
            }
        }

        let enforce_local_only = must_be_local || budget_forced_local;
        let effective_cap = if enforce_local_only {
            Capability::Local
        } else {
            req.capability
        };

        let is_eligible = |ep: &BrainEndpoint| -> bool {
            if !ep.enabled {
                return false;
            }
            if !ep.has_available_slot(req.now_epoch_ms) {
                return false;
            }
            if ep.kind == BrainKind::ExternalAgent && req.capability != Capability::Delegate {
                return false;
            }
            if enforce_local_only {
                // Physical block of ALL CloudApi & ExternalAgent!
                if ep.kind != BrainKind::LocalTool || !ep.has_capability(Capability::Local) {
                    return false;
                }
            }
            true
        };

        // 5a. Check scenario slot override first (if present & eligible)
        if let Some(scenario) = req.scenario {
            if let Some(override_id) = config.scenario_slots.get(scenario) {
                if let Some(ep) = config.find_endpoint(override_id) {
                    if scenario == ScenarioSlotKind::PrivacyLocal
                        && (ep.kind != BrainKind::LocalTool
                            || !ep.has_capability(Capability::Local))
                    {
                        return Err(BrainError::PrivacyBlocked {
                            reason: format!(
                                "privacy_local override {:?} is not a LocalTool with Capability::Local",
                                ep.id
                            ),
                        });
                    }
                    if is_eligible(ep) {
                        return Ok(build_resolution(
                            config,
                            ep,
                            req,
                            must_be_local,
                            degraded_reason,
                            "scenario_slot",
                        ));
                    }
                }
            }
        }

        // 5b. Prefer primary endpoint if it satisfies eligibility & required capability
        if let Some(ref primary_id) = config.primary_endpoint_id {
            if let Some(ep) = config.find_endpoint(primary_id) {
                if is_eligible(ep) && ep.has_capability(effective_cap) {
                    return Ok(build_resolution(
                        config,
                        ep,
                        req,
                        must_be_local,
                        degraded_reason,
                        "primary_endpoint",
                    ));
                }
            }
        }

        // 5c. Auto-match remaining eligible endpoints carrying effective_cap,
        //     ranking by fastest measured TTFT first, then installed+logged-in local tools.
        let mut candidates: Vec<&BrainEndpoint> = config
            .endpoints
            .iter()
            .filter(|ep| is_eligible(ep) && ep.has_capability(effective_cap))
            .collect();

        if candidates.is_empty() && !enforce_local_only {
            // Soft fallback to any eligible Chat-capable endpoint when specialized tag (e.g. Fast) is absent.
            candidates = config
                .endpoints
                .iter()
                .filter(|ep| is_eligible(ep) && ep.has_capability(Capability::Chat))
                .collect();
        }

        candidates.sort_unstable_by(|a, b| {
            let ta = a.best_measured_ttft_ms().unwrap_or(f64::INFINITY);
            let tb = b.best_measured_ttft_ms().unwrap_or(f64::INFINITY);
            ta.total_cmp(&tb)
                .then_with(|| (b.installed && b.logged_in).cmp(&(a.installed && a.logged_in)))
                .then_with(|| a.id.cmp(&b.id))
        });

        if let Some(chosen) = candidates.first() {
            let via = if budget_forced_local {
                "budget_local_degrade"
            } else if must_be_local {
                "privacy_local_match"
            } else {
                "capability_auto_match"
            };
            return Ok(build_resolution(
                config,
                chosen,
                req,
                must_be_local,
                degraded_reason,
                via,
            ));
        }

        // Clear typed error when nothing eligible remains
        if must_be_local {
            Err(BrainError::PrivacyBlocked {
                reason: "fail-closed privacy guard blocked all cloud/external endpoints and no Capability::Local endpoint is enabled".to_string(),
            })
        } else if budget_forced_local {
            Err(BrainError::BudgetLimitReached {
                scope: "auto_degrade_to_local".to_string(),
                reason: degraded_reason.unwrap_or_else(|| {
                    "budget hard cap reached and no local fallback available".to_string()
                }),
            })
        } else {
            Err(BrainError::NoCapableEndpoint {
                reason: format!(
                    "no enabled, non-cooled endpoint found for capability '{}'",
                    req.capability
                ),
            })
        }
    }
}

fn build_resolution(
    config: &BrainConfig,
    ep: &BrainEndpoint,
    req: &ResolveRequest,
    privacy_enforced_local: bool,
    degraded_reason: Option<String>,
    selected_via: &str,
) -> BrainResolution {
    // Pick best matching model on this endpoint (preferring selected_model_id if capable, else fastest matching model).
    let chosen_model = ep
        .effective_model()
        .filter(|m| !m.deprecated)
        .or_else(|| {
            ep.models
                .iter()
                .filter(|m| !m.deprecated && m.capabilities.contains(&req.capability))
                .min_by(|a, b| {
                    let ta = a
                        .benchmark
                        .as_ref()
                        .and_then(|x| x.ttft_ms)
                        .unwrap_or(f64::INFINITY);
                    let tb = b
                        .benchmark
                        .as_ref()
                        .and_then(|x| x.ttft_ms)
                        .unwrap_or(f64::INFINITY);
                    ta.total_cmp(&tb)
                })
        })
        .or_else(|| ep.effective_model());

    let model_id = chosen_model
        .map(|m| m.id.clone())
        .or_else(|| ep.selected_model_id.clone());
    let supports_reasoning = chosen_model.is_some_and(|m| m.supports_reasoning);
    let reasoning_params = config.reasoning_effort.to_provider_params(
        &ep.provider,
        supports_reasoning,
        req.task_complexity,
    );

    let slot = ep.available_slot(req.now_epoch_ms);
    let external_guardrail = if ep.kind == BrainKind::ExternalAgent {
        Some(
            ep.external_guardrail
                .unwrap_or(ExternalAgentGuardrail::ReadOnlyQa),
        )
    } else {
        None
    };

    BrainResolution {
        endpoint_id: ep.id.clone(),
        display_name: ep.display_name.clone(),
        provider: ep.provider.clone(),
        brand_icon_id: ep.brand_icon_id.clone(),
        kind: ep.kind,
        model_id,
        slot_id: slot.map(|s| s.slot_id.clone()),
        vault_key_ref: slot.and_then(|s| s.vault_key_ref.clone()),
        network_route: ep.network_route,
        reasoning_params,
        privacy_enforced_local,
        degraded_reason,
        external_guardrail,
        selected_via: selected_via.to_string(),
    }
}
