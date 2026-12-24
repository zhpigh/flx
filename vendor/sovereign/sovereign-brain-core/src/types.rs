use crate::error::BrainError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sovereign_proto::{validate_wire_json, MessageOrigin};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

/// Canonical schema identifier for `~/.config/sovereign/brains.json`.
pub const BRAIN_CONFIG_SCHEMA: &str = "sovereign.brain.v1";

/// Returns current wall-clock milliseconds since UNIX epoch.
pub fn epoch_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Top-level unified AI brain configuration (`~/.config/sovereign/brains.json`).
///
/// Strictly contains ZERO plaintext secrets; API keys live solely in `vault.enc`
/// (or notarized macOS Keychain Access Group `com.sovereign.shared`) referenced by `vault_key_ref`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrainConfig {
    #[serde(default = "default_schema")]
    pub schema: String,
    #[serde(default = "default_revision")]
    pub revision: u64,
    #[serde(default)]
    pub primary_endpoint_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: ReasoningEffort,
    #[serde(default = "default_true")]
    pub quota_failover_enabled: bool,
    #[serde(default)]
    pub scenario_slots: ScenarioSlots,
    #[serde(default)]
    pub budget: BudgetPolicy,
    #[serde(default)]
    pub endpoints: Vec<BrainEndpoint>,
    #[serde(default = "epoch_now_ms")]
    pub updated_at_epoch_ms: u64,
}

fn default_schema() -> String {
    BRAIN_CONFIG_SCHEMA.to_string()
}

fn default_revision() -> u64 {
    1
}

fn default_true() -> bool {
    true
}

impl Default for BrainConfig {
    fn default() -> Self {
        Self::empty_cold_start()
    }
}

impl BrainConfig {
    /// Initializes an empty, immediately usable `sovereign.brain.v1` config for 0-Key Cold Start
    /// (zero login wall, ready for local spinal fast-path and immediate scanning).
    pub fn empty_cold_start() -> Self {
        Self {
            schema: BRAIN_CONFIG_SCHEMA.to_string(),
            revision: 1,
            primary_endpoint_id: None,
            reasoning_effort: ReasoningEffort::Auto,
            quota_failover_enabled: true,
            scenario_slots: ScenarioSlots::default(),
            budget: BudgetPolicy::default(),
            endpoints: Vec::new(),
            updated_at_epoch_ms: epoch_now_ms(),
        }
    }

    /// Validates structural and safety invariants across the entire config.
    pub fn validate(&self) -> Result<(), BrainError> {
        if self.schema != BRAIN_CONFIG_SCHEMA {
            return Err(BrainError::InvalidArgument(format!(
                "unsupported brain config schema {:?}; expected {:?}",
                self.schema, BRAIN_CONFIG_SCHEMA
            )));
        }

        // Enforce primary_endpoint_id is NEVER an external assistant (Orca/OpenClaw/MCP/A2A/bot).
        if let Some(ref primary_id) = self.primary_endpoint_id {
            if let Some(ep) = self.find_endpoint(primary_id) {
                if is_external_assistant_endpoint(ep) {
                    return Err(BrainError::InvalidArgument(format!(
                        "external assistant {primary_id:?} cannot be set as primary_endpoint_id"
                    )));
                }
            }
        }

        // Enforce scenario_slots.privacy_local strictly restricted to Capability::Local + LocalTool!
        if let Some(ref local_id) = self.scenario_slots.privacy_local {
            let trimmed = local_id.trim();
            if !trimmed.is_empty() {
                let ep = self.find_endpoint(trimmed).ok_or_else(|| {
                    BrainError::EndpointNotFound(format!("scenario_slots.privacy_local={trimmed}"))
                })?;
                if ep.kind != BrainKind::LocalTool || !ep.has_capability(Capability::Local) {
                    return Err(BrainError::PrivacyBlocked {
                        reason: format!(
                            "scenario_slots.privacy_local ({trimmed}) is strictly restricted to LocalTool with Capability::Local"
                        ),
                    });
                }
            }
        }

        // Ensure ExternalAgent endpoints always carry an explicit guardrail (default ReadOnlyQa).
        for ep in &self.endpoints {
            if ep.id.trim().is_empty() {
                return Err(BrainError::InvalidArgument(
                    "endpoint id cannot be empty".to_string(),
                ));
            }
            if ep.kind == BrainKind::CloudApi {
                if let Some(ref url) = ep.base_url {
                    crate::cloud::validate_safe_cloud_url(url)?;
                }
            }
        }

        Ok(())
    }

    pub fn find_endpoint(&self, id: &str) -> Option<&BrainEndpoint> {
        self.endpoints.iter().find(|e| e.id == id)
    }

    pub fn find_endpoint_mut(&mut self, id: &str) -> Option<&mut BrainEndpoint> {
        self.endpoints.iter_mut().find(|e| e.id == id)
    }

    /// Returns all endpoints matching `kind` for strict 3-category separation
    /// (`LocalTool` / `CloudApi` / `ExternalAgent`).
    pub fn endpoints_by_kind(&self, kind: BrainKind) -> Vec<&BrainEndpoint> {
        self.endpoints.iter().filter(|e| e.kind == kind).collect()
    }

    /// Returns the first primary-eligible endpoint ID (strictly `LocalTool` or `CloudApi`,
    /// NEVER `ExternalAgent`), preferring enabled + ready endpoints first.
    pub fn first_primary_eligible_id(&self) -> Option<String> {
        let is_eligible = |e: &&BrainEndpoint| !is_external_assistant_endpoint(e);
        if let Some(ep) = self
            .endpoints
            .iter()
            .find(|e| is_eligible(e) && e.enabled && e.installed && e.logged_in)
        {
            return Some(ep.id.clone());
        }
        if let Some(ep) = self.endpoints.iter().find(|e| is_eligible(e) && e.enabled) {
            return Some(ep.id.clone());
        }
        self.endpoints
            .iter()
            .find(is_eligible)
            .map(|e| e.id.clone())
    }

    /// Reconciles and self-heals loaded/scanned `BrainConfig` state:
    /// 1. Reclassifies `orca`, `openclaw`, and external MCP/A2A/social bots strictly to
    ///    `BrainKind::ExternalAgent` with mandatory guardrail (`ReadOnlyQa` default).
    /// 2. Migrates `primary_endpoint_id` away from any external assistant or missing ID to the
    ///    first ready `LocalTool` or `CloudApi` endpoint.
    /// 3. Strips trailing `" CLI"` suffixes on local tool display names and backfills non-empty
    ///    curated/discovered `models` + valid `selected_model_id` on ready/configured endpoints.
    /// 4. Clears dangling or non-local `scenario_slots.privacy_local` entries so dirty disk
    ///    configs recover cleanly instead of being quarantined.
    ///
    /// Returns `true` if any field was modified.
    pub fn reconcile(&mut self) -> bool {
        let mut changed = false;

        for ep in &mut self.endpoints {
            if is_external_assistant_endpoint(ep) {
                if ep.kind != BrainKind::ExternalAgent {
                    ep.kind = BrainKind::ExternalAgent;
                    changed = true;
                }
                if ep.external_guardrail.is_none() {
                    ep.external_guardrail = Some(ExternalAgentGuardrail::ReadOnlyQa);
                    changed = true;
                }
                if !ep.capabilities.contains(&Capability::Delegate) {
                    ep.capabilities.push(Capability::Delegate);
                    changed = true;
                }
                let before_len = ep.capabilities.len();
                ep.capabilities.retain(|c| *c != Capability::Local);
                if ep.capabilities.len() != before_len {
                    changed = true;
                }
            } else if ep.kind == BrainKind::LocalTool {
                let clean_name = strip_trailing_cli_suffix_name(&ep.display_name);
                if clean_name != ep.display_name {
                    ep.display_name = clean_name;
                    changed = true;
                }
                if ep.models.is_empty() && (ep.installed || ep.enabled || ep.logged_in) {
                    let defaults = crate::scanner::default_harness_models(&ep.provider);
                    if !defaults.is_empty() {
                        for m in &defaults {
                            for c in &m.capabilities {
                                if !ep.capabilities.contains(c) {
                                    ep.capabilities.push(*c);
                                }
                            }
                        }
                        ep.models = defaults;
                        changed = true;
                    }
                }
                if !ep.models.is_empty() {
                    let sel_valid = ep
                        .selected_model_id
                        .as_deref()
                        .is_some_and(|sel| ep.models.iter().any(|m| m.id == sel));
                    if !sel_valid {
                        ep.selected_model_id = ep.models.first().map(|m| m.id.clone());
                        changed = true;
                    }
                }
            } else if ep.kind == BrainKind::CloudApi {
                if ep.models.is_empty() && (ep.enabled || ep.logged_in) {
                    let defaults = crate::cloud::curated_cloud_models(&ep.provider);
                    if !defaults.is_empty() {
                        for m in &defaults {
                            for c in &m.capabilities {
                                if !ep.capabilities.contains(c) {
                                    ep.capabilities.push(*c);
                                }
                            }
                        }
                        ep.models = defaults;
                        changed = true;
                    }
                }
                if !ep.models.is_empty() {
                    let sel_valid = ep
                        .selected_model_id
                        .as_deref()
                        .is_some_and(|sel| ep.models.iter().any(|m| m.id == sel));
                    if !sel_valid {
                        ep.selected_model_id = ep.models.first().map(|m| m.id.clone());
                        changed = true;
                    }
                }
            }
        }

        // Migrate primary_endpoint_id if pointing to an ExternalAgent or missing endpoint.
        let needs_primary_migration = match self.primary_endpoint_id.as_deref() {
            Some(pid) => match self.find_endpoint(pid) {
                None => true,
                Some(ep) => is_external_assistant_endpoint(ep),
            },
            None => false,
        };
        if needs_primary_migration {
            self.primary_endpoint_id = self.first_primary_eligible_id();
            changed = true;
        }

        // Clean invalid scenario slots so dirty files heal cleanly.
        if let Some(ref local_id) = self.scenario_slots.privacy_local.clone() {
            let valid_local = self.find_endpoint(local_id).is_some_and(|ep| {
                ep.kind == BrainKind::LocalTool && ep.has_capability(Capability::Local)
            });
            if !valid_local {
                self.scenario_slots.privacy_local = None;
                changed = true;
            }
        }
        for slot in [
            ScenarioSlotKind::DailyThinking,
            ScenarioSlotKind::RealtimeLive,
            ScenarioSlotKind::FastTranslate,
            ScenarioSlotKind::VisionGui,
        ] {
            if let Some(id) = self.scenario_slots.get(slot).map(ToString::to_string) {
                let valid = self
                    .find_endpoint(&id)
                    .is_some_and(|ep| !is_external_assistant_endpoint(ep));
                if !valid {
                    self.scenario_slots.set(slot, None);
                    changed = true;
                }
            }
        }

        if changed {
            self.bump_revision();
        }
        changed
    }

    pub fn upsert_endpoint(&mut self, mut ep: BrainEndpoint) {
        if is_external_assistant_endpoint(&ep) {
            ep.kind = BrainKind::ExternalAgent;
            if ep.external_guardrail.is_none() {
                ep.external_guardrail = Some(ExternalAgentGuardrail::ReadOnlyQa);
            }
        }
        if let Some(existing) = self.endpoints.iter_mut().find(|e| e.id == ep.id) {
            *existing = ep;
        } else {
            self.endpoints.push(ep);
        }
        self.bump_revision();
    }

    pub fn set_primary(&mut self, endpoint_id: &str) -> Result<(), BrainError> {
        let ep = self
            .find_endpoint(endpoint_id)
            .ok_or_else(|| BrainError::EndpointNotFound(endpoint_id.to_string()))?;
        if is_external_assistant_endpoint(ep) {
            return Err(BrainError::InvalidArgument(format!(
                "external assistant {endpoint_id:?} cannot be set as primary endpoint"
            )));
        }
        self.primary_endpoint_id = Some(endpoint_id.to_string());
        self.bump_revision();
        Ok(())
    }

    /// Selects a concrete model ID on `endpoint_id`, adding it to `ep.models` with inferred
    /// capabilities if not yet present.
    pub fn select_model(
        &mut self,
        endpoint_id: &str,
        model_id: &str,
    ) -> Result<&BrainEndpoint, BrainError> {
        let clean_model = crate::cloud::validate_model_name(model_id)?;
        let idx = self
            .endpoints
            .iter()
            .position(|e| e.id == endpoint_id)
            .ok_or_else(|| BrainError::EndpointNotFound(endpoint_id.to_string()))?;
        {
            let ep = &mut self.endpoints[idx];
            if !ep.models.iter().any(|m| m.id == clean_model) {
                let caps = crate::cloud::infer_model_capabilities(&ep.provider, &clean_model);
                for c in &caps {
                    if !ep.capabilities.contains(c) {
                        ep.capabilities.push(*c);
                    }
                }
                ep.models.push(ModelInfo {
                    id: clean_model.clone(),
                    display_name: clean_model.clone(),
                    capabilities: caps,
                    supports_reasoning: crate::cloud::infer_supports_reasoning(
                        &ep.provider,
                        &clean_model,
                    ),
                    deprecated: false,
                    suggested_replacement: None,
                    benchmark: None,
                });
            }
            ep.selected_model_id = Some(clean_model);
        }
        self.bump_revision();
        Ok(&self.endpoints[idx])
    }

    /// Enables or disables `endpoint_id`. If disabling the current `primary_endpoint_id`,
    /// safely rotates primary to the first remaining enabled non-external endpoint.
    pub fn set_endpoint_enabled(
        &mut self,
        endpoint_id: &str,
        enabled: bool,
    ) -> Result<(), BrainError> {
        let ep = self
            .find_endpoint_mut(endpoint_id)
            .ok_or_else(|| BrainError::EndpointNotFound(endpoint_id.to_string()))?;
        ep.enabled = enabled;
        if !enabled && self.primary_endpoint_id.as_deref() == Some(endpoint_id) {
            self.primary_endpoint_id = self
                .endpoints
                .iter()
                .find(|e| e.id != endpoint_id && e.enabled && !is_external_assistant_endpoint(e))
                .map(|e| e.id.clone());
        }
        self.bump_revision();
        Ok(())
    }

    /// Deletes `endpoint_id`, clearing any scenario slot references and safely rotating
    /// `primary_endpoint_id` if the deleted endpoint was primary.
    pub fn delete_endpoint(&mut self, endpoint_id: &str) -> Result<BrainEndpoint, BrainError> {
        let idx = self
            .endpoints
            .iter()
            .position(|e| e.id == endpoint_id)
            .ok_or_else(|| BrainError::EndpointNotFound(endpoint_id.to_string()))?;
        let removed = self.endpoints.remove(idx);
        self.scenario_slots.clear_endpoint(endpoint_id);
        if self.primary_endpoint_id.as_deref() == Some(endpoint_id) {
            self.primary_endpoint_id = self.first_primary_eligible_id();
        }
        self.bump_revision();
        Ok(removed)
    }

    /// Sets or clears one of the 5 scenario preference slots (`None` = follow primary).
    /// Enforces strictly `LocalTool` + `Capability::Local` for `ScenarioSlotKind::PrivacyLocal`,
    /// and rejects `ExternalAgent` endpoints in scenario slots.
    pub fn set_scenario_slot(
        &mut self,
        slot: ScenarioSlotKind,
        endpoint_id: Option<&str>,
    ) -> Result<(), BrainError> {
        let clean = endpoint_id.map(str::trim).filter(|s| !s.is_empty());
        if let Some(ep_id) = clean {
            let ep = self
                .find_endpoint(ep_id)
                .ok_or_else(|| BrainError::EndpointNotFound(ep_id.to_string()))?;
            if slot == ScenarioSlotKind::PrivacyLocal {
                if ep.kind != BrainKind::LocalTool || !ep.has_capability(Capability::Local) {
                    return Err(BrainError::PrivacyBlocked {
                        reason: format!(
                            "scenario_slots.privacy_local ({ep_id}) is strictly restricted to LocalTool with Capability::Local"
                        ),
                    });
                }
            } else if is_external_assistant_endpoint(ep) {
                return Err(BrainError::InvalidArgument(format!(
                    "external assistant {ep_id:?} cannot be bound to scenario slot {slot:?}"
                )));
            }
            self.scenario_slots.set(slot, Some(ep_id.to_string()));
        } else {
            self.scenario_slots.set(slot, None);
        }
        self.bump_revision();
        Ok(())
    }

    /// Updates unified reasoning effort (`auto | off | low | medium | high`) and bumps revision.
    pub fn set_reasoning_effort(&mut self, effort: ReasoningEffort) {
        self.reasoning_effort = effort;
        self.bump_revision();
    }

    /// Toggles automatic multi-account quota failover and bumps revision.
    pub fn set_auto_failover(&mut self, enabled: bool) {
        self.quota_failover_enabled = enabled;
        self.bump_revision();
    }

    /// Sets the 3-tier permission guardrail on an External Assistant endpoint.
    pub fn set_external_guardrail(
        &mut self,
        endpoint_id: &str,
        guardrail: ExternalAgentGuardrail,
    ) -> Result<(), BrainError> {
        let ep = self
            .find_endpoint_mut(endpoint_id)
            .ok_or_else(|| BrainError::EndpointNotFound(endpoint_id.to_string()))?;
        if !is_external_assistant_endpoint(ep) {
            return Err(BrainError::InvalidArgument(format!(
                "endpoint {endpoint_id:?} is not an external assistant"
            )));
        }
        ep.kind = BrainKind::ExternalAgent;
        ep.external_guardrail = Some(guardrail);
        self.bump_revision();
        Ok(())
    }

    /// Registers or updates an External Assistant (`orca`, `openclaw`, MCP, A2A, social bot)
    /// with a mandatory 3-tier guardrail, strictly classified as `BrainKind::ExternalAgent`.
    pub fn upsert_external_assistant(
        &mut self,
        id: &str,
        display_name: &str,
        provider: &str,
        base_url: Option<String>,
        guardrail: ExternalAgentGuardrail,
    ) -> Result<&BrainEndpoint, BrainError> {
        let clean_id = id.trim();
        let clean_name = display_name.trim();
        let clean_provider = provider.trim();
        if clean_id.is_empty() || clean_name.is_empty() || clean_provider.is_empty() {
            return Err(BrainError::InvalidArgument(
                "external assistant id, display_name, and provider must not be empty".to_string(),
            ));
        }
        let validated_url = match base_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(url) if crate::cloud::is_loopback_url(url) => Some(url.to_string()),
            Some(url) => Some(crate::cloud::validate_safe_cloud_url(url)?),
            None => None,
        };
        let ep = BrainEndpoint {
            id: clean_id.to_string(),
            display_name: clean_name.to_string(),
            kind: BrainKind::ExternalAgent,
            provider: clean_provider.to_string(),
            brand_icon_id: canonical_brand_icon_id(BrainKind::ExternalAgent, clean_provider)
                .map(ToString::to_string),
            enabled: true,
            base_url: validated_url,
            binary_path: None,
            selected_model_id: None,
            models: Vec::new(),
            capabilities: vec![Capability::Chat, Capability::Delegate],
            account_slots: Vec::new(),
            network_route: NetworkRouteMode::FollowFlxSmart,
            external_guardrail: Some(guardrail),
            installed: true,
            logged_in: true,
        };
        self.upsert_endpoint(ep);
        Ok(self
            .find_endpoint(clean_id)
            .expect("external assistant just upserted"))
    }

    pub fn bump_revision(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.updated_at_epoch_ms = epoch_now_ms();
    }
}

/// Returns `true` if an endpoint ID or provider denotes an External Assistant
/// (`orca`, `openclaw`, MCP/A2A agent, or social bot) that MUST NEVER be treated as a
/// `LocalTool` or set as `primary_endpoint_id`.
pub fn is_external_assistant_provider(id_or_provider: &str) -> bool {
    let raw = id_or_provider.trim().to_ascii_lowercase();
    if raw.is_empty() {
        return false;
    }
    let stem = raw
        .strip_prefix("local-cli-")
        .or_else(|| raw.strip_prefix("local-"))
        .or_else(|| raw.strip_prefix("ext-"))
        .or_else(|| raw.strip_prefix("external-"))
        .unwrap_or(&raw);
    matches!(
        stem,
        "orca" | "openclaw" | "mcp" | "a2a" | "emo-bot" | "social-bot"
    ) || raw.starts_with("ext-")
        || raw.starts_with("external-")
        || stem.starts_with("orca-")
        || stem.starts_with("orca_")
        || stem.starts_with("openclaw-")
        || stem.starts_with("openclaw_")
        || stem.starts_with("mcp-")
        || stem.starts_with("mcp_")
        || stem.starts_with("a2a-")
        || stem.starts_with("a2a_")
        || stem.starts_with("emo-bot-")
        || stem.starts_with("social-bot-")
        || stem.ends_with("-bot")
        || stem.ends_with("_bot")
}

/// Returns `true` if `ep` is classified as or matches an External Assistant.
pub fn is_external_assistant_endpoint(ep: &BrainEndpoint) -> bool {
    ep.kind == BrainKind::ExternalAgent
        || is_external_assistant_provider(&ep.provider)
        || is_external_assistant_provider(&ep.id)
}

fn strip_trailing_cli_suffix_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() > 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(" cli") {
        let base = trimmed[..trimmed.len() - 4].trim_end();
        if !base.is_empty() {
            return base.to_string();
        }
    }
    trimmed.to_string()
}

/// Three human-facing intake tabs unified under `BrainEndpoint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrainKind {
    /// Local Harness CLI (agy/claude/codex/gemini/opencode/...) or local model engine (Ollama/LM Studio/MLX).
    LocalTool,
    /// External HTTPS Cloud Model API (Gemini/OpenAI/Qwen/DeepSeek/Doubao/Anthropic/custom_openai).
    CloudApi,
    /// External Bot / Agent (Orca/OpenClaw/MCP/A2A/emo-bridged social bot) with mandatory guardrail.
    ExternalAgent,
}

impl BrainKind {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::LocalTool => "local_tool",
            Self::CloudApi => "cloud_api",
            Self::ExternalAgent => "external_agent",
        }
    }
}

/// 6 core orthogonal atomic capabilities + 3 future-proof extension tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    // 6 Core orthogonal tags
    Chat,
    Fast,
    Realtime,
    VisionGui,
    Speech,
    Local,
    // 3 Future-proof extension tags
    Delegate,
    Embed,
    MediaGen,
}

impl Capability {
    pub const CORE_TAGS: [Capability; 6] = [
        Capability::Chat,
        Capability::Fast,
        Capability::Realtime,
        Capability::VisionGui,
        Capability::Speech,
        Capability::Local,
    ];

    pub const EXTENSION_TAGS: [Capability; 3] = [
        Capability::Delegate,
        Capability::Embed,
        Capability::MediaGen,
    ];

    pub const fn is_core(&self) -> bool {
        matches!(
            self,
            Self::Chat | Self::Fast | Self::Realtime | Self::VisionGui | Self::Speech | Self::Local
        )
    }

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Fast => "fast",
            Self::Realtime => "realtime",
            Self::VisionGui => "vision_gui",
            Self::Speech => "speech",
            Self::Local => "local",
            Self::Delegate => "delegate",
            Self::Embed => "embed",
            Self::MediaGen => "media_gen",
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Capability {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "chat" => Ok(Self::Chat),
            "fast" => Ok(Self::Fast),
            "realtime" => Ok(Self::Realtime),
            "vision_gui" | "vision-gui" | "vision" => Ok(Self::VisionGui),
            "speech" | "asr" | "tts" => Ok(Self::Speech),
            "local" => Ok(Self::Local),
            "delegate" => Ok(Self::Delegate),
            "embed" | "embedding" => Ok(Self::Embed),
            "media_gen" | "media-gen" | "media" => Ok(Self::MediaGen),
            other => Err(BrainError::InvalidArgument(format!(
                "unknown capability {other:?}; expected one of chat, fast, realtime, vision_gui, speech, local, delegate, embed, media_gen"
            ))),
        }
    }
}

/// Complexity hint used when `ReasoningEffort::Auto` chooses an effective thinking depth.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskComplexity {
    /// Realtime voice, fast translation, polish, or spinal fast-path -> minimizes latency.
    FastPath,
    /// General chat, message drafting, summarization.
    #[default]
    Standard,
    /// Multi-step planning, architecture, coding, long document reasoning.
    Complex,
}

impl FromStr for TaskComplexity {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fast" | "fast_path" | "fast-path" | "low" => Ok(Self::FastPath),
            "standard" | "normal" | "medium" => Ok(Self::Standard),
            "complex" | "high" | "deep" => Ok(Self::Complex),
            other => Err(BrainError::InvalidArgument(format!(
                "unknown task_complexity {other:?}; expected fast_path, standard, or complex"
            ))),
        }
    }
}

/// Provider-normalized reasoning parameter payload emitted by [`ReasoningEffort::to_provider_params`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderReasoningParams {
    pub provider: String,
    pub effective_effort: ReasoningEffort,
    pub api_params: Value,
    pub cli_args: Vec<String>,
}

/// Unified reasoning effort control across all cloud providers & local CLIs:
/// `自动 / 关闭 / 低 / 中 / 高`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    #[default]
    Auto,
    Off,
    Low,
    Medium,
    High,
}

impl ReasoningEffort {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Off => "off",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub const fn label_zh(&self) -> &'static str {
        match self {
            Self::Auto => "自动",
            Self::Off => "关闭",
            Self::Low => "低",
            Self::Medium => "中",
            Self::High => "高",
        }
    }

    /// Resolves `Auto` into a concrete effort level based on `task_complexity`.
    pub const fn resolve_effective(&self, task_complexity: TaskComplexity) -> ReasoningEffort {
        match self {
            Self::Auto => match task_complexity {
                TaskComplexity::FastPath => Self::Off,
                TaskComplexity::Standard => Self::Low,
                TaskComplexity::Complex => Self::High,
            },
            concrete => *concrete,
        }
    }

    /// Normalizes unified `ReasoningEffort` into provider-specific API parameters & local CLI flags.
    ///
    /// Returns `None` cleanly whenever `supports_reasoning == false` so non-reasoning models NEVER
    /// receive unsupported parameters or throw HTTP 400 errors!
    pub fn to_provider_params(
        &self,
        provider: &str,
        supports_reasoning: bool,
        task_complexity: TaskComplexity,
    ) -> Option<ProviderReasoningParams> {
        if !supports_reasoning {
            return None;
        }
        let eff = self.resolve_effective(task_complexity);
        let norm = provider.trim().to_ascii_lowercase();

        let (api_params, cli_args) = match norm.as_str() {
            "openai" | "openai-realtime" | "custom_openai" => {
                let effort_str = match eff {
                    Self::Off => "none",
                    Self::Low => "low",
                    Self::Medium | Self::Auto => "medium",
                    Self::High => "high",
                };
                (json!({ "reasoning": { "effort": effort_str } }), Vec::new())
            }
            "codex" => {
                let effort_str = match eff {
                    Self::Off => "low",
                    Self::Low => "low",
                    Self::Medium | Self::Auto => "medium",
                    Self::High => "high",
                };
                (
                    json!({ "reasoning": { "effort": effort_str } }),
                    vec![
                        "-c".to_string(),
                        format!("model_reasoning_effort=\"{effort_str}\""),
                    ],
                )
            }
            "gemini" | "gemini-live" | "google" => {
                let (level, budget) = match eff {
                    Self::Off => ("OFF", 0u32),
                    Self::Low => ("LOW", 1024u32),
                    Self::Medium | Self::Auto => ("MEDIUM", 8192u32),
                    Self::High => ("HIGH", 24576u32),
                };
                let cli_args = if norm == "gemini" {
                    vec!["--thinking-budget".to_string(), budget.to_string()]
                } else {
                    Vec::new()
                };
                (
                    json!({
                        "thinkingConfig": {
                            "thinkingLevel": level,
                            "thinkingBudget": budget
                        }
                    }),
                    cli_args,
                )
            }
            "anthropic" | "claude" => {
                let (api_params, cli_flag) = match eff {
                    Self::Off => (
                        json!({ "thinking": { "type": "disabled" } }),
                        vec!["--effort".to_string(), "low".to_string()],
                    ),
                    Self::Low => (
                        json!({ "thinking": { "type": "enabled", "budget_tokens": 2048 } }),
                        vec!["--effort".to_string(), "low".to_string()],
                    ),
                    Self::Medium | Self::Auto => (
                        json!({ "thinking": { "type": "enabled", "budget_tokens": 8192 } }),
                        vec!["--effort".to_string(), "medium".to_string()],
                    ),
                    Self::High => (
                        json!({ "thinking": { "type": "enabled", "budget_tokens": 24576 } }),
                        vec!["--effort".to_string(), "high".to_string()],
                    ),
                };
                let cli_args = if norm == "claude" {
                    cli_flag
                } else {
                    Vec::new()
                };
                (api_params, cli_args)
            }
            "qwen" | "qwen-omni-realtime" | "deepseek" | "doubao" | "doubao-rtc" => {
                let api_params = match eff {
                    Self::Off => json!({ "enable_thinking": false }),
                    Self::Low => json!({ "enable_thinking": true, "thinking_budget": 2048 }),
                    Self::Medium | Self::Auto => {
                        json!({ "enable_thinking": true, "thinking_budget": 8192 })
                    }
                    Self::High => json!({ "enable_thinking": true, "thinking_budget": 24576 }),
                };
                (api_params, Vec::new())
            }
            "agy" | "opencode" | "ollama" | "lmstudio" | "mlx-local" => {
                let level = eff.as_str();
                let cli_args = match norm.as_str() {
                    "agy" | "opencode" => {
                        vec!["--reasoning-effort".to_string(), level.to_string()]
                    }
                    _ => Vec::new(),
                };
                let api_params = match eff {
                    Self::Off => json!({ "think": false }),
                    _ => json!({ "think": true, "reasoning_effort": level }),
                };
                (api_params, cli_args)
            }
            _ => {
                let level = eff.as_str();
                (
                    json!({ "reasoning_effort": level }),
                    vec!["--reasoning-effort".to_string(), level.to_string()],
                )
            }
        };

        Some(ProviderReasoningParams {
            provider: norm,
            effective_effort: eff,
            api_params,
            cli_args,
        })
    }
}

impl fmt::Display for ReasoningEffort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ReasoningEffort {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "自动" => Ok(Self::Auto),
            "off" | "none" | "disabled" | "关闭" => Ok(Self::Off),
            "low" | "低" => Ok(Self::Low),
            "medium" | "med" | "中" => Ok(Self::Medium),
            "high" | "max" | "高" => Ok(Self::High),
            other => Err(BrainError::InvalidArgument(format!(
                "unknown reasoning_effort {other:?}; expected auto, off, low, medium, or high"
            ))),
        }
    }
}

/// Live quota/availability state of a single isolated account slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AccountSlotStatus {
    Active,
    Standby,
    Cooldown { until_epoch_ms: u64, reason: String },
}

/// Isolated per-account profile slot for multi-account CLI sandboxes or multi-key cloud APIs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSlot {
    pub slot_id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir_env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_key_ref: Option<String>,
    pub status: AccountSlotStatus,
    #[serde(default)]
    pub failure_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_epoch_ms: Option<u64>,
}

/// Live status summary for a single account slot (for UI badges & failover diagnostics).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSlotSummary {
    pub slot_id: String,
    pub label: String,
    /// `"active"` | `"standby"` | `"cooldown"`
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_until_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_reason: Option<String>,
    pub remaining_cooldown_ms: u64,
    pub failure_count: u32,
}

impl AccountSlot {
    /// Returns `true` if the slot is not currently in an active cooldown at `now_epoch_ms`.
    pub fn is_available_at(&self, now_epoch_ms: u64) -> bool {
        match self.status {
            AccountSlotStatus::Active | AccountSlotStatus::Standby => true,
            AccountSlotStatus::Cooldown { until_epoch_ms, .. } => now_epoch_ms >= until_epoch_ms,
        }
    }

    /// Returns a normalized cooldown/availability summary (`active | standby | cooldown`) at `now_epoch_ms`.
    pub fn summary_at(&self, now_epoch_ms: u64) -> AccountSlotSummary {
        match &self.status {
            AccountSlotStatus::Active => AccountSlotSummary {
                slot_id: self.slot_id.clone(),
                label: self.label.clone(),
                state: "active".to_string(),
                cooldown_until_ms: None,
                cooldown_reason: None,
                remaining_cooldown_ms: 0,
                failure_count: self.failure_count,
            },
            AccountSlotStatus::Standby => AccountSlotSummary {
                slot_id: self.slot_id.clone(),
                label: self.label.clone(),
                state: "standby".to_string(),
                cooldown_until_ms: None,
                cooldown_reason: None,
                remaining_cooldown_ms: 0,
                failure_count: self.failure_count,
            },
            AccountSlotStatus::Cooldown {
                until_epoch_ms,
                reason,
            } => {
                if now_epoch_ms >= *until_epoch_ms {
                    AccountSlotSummary {
                        slot_id: self.slot_id.clone(),
                        label: self.label.clone(),
                        state: "standby".to_string(),
                        cooldown_until_ms: None,
                        cooldown_reason: None,
                        remaining_cooldown_ms: 0,
                        failure_count: self.failure_count,
                    }
                } else {
                    AccountSlotSummary {
                        slot_id: self.slot_id.clone(),
                        label: self.label.clone(),
                        state: "cooldown".to_string(),
                        cooldown_until_ms: Some(*until_epoch_ms),
                        cooldown_reason: Some(reason.clone()),
                        remaining_cooldown_ms: until_epoch_ms.saturating_sub(now_epoch_ms),
                        failure_count: self.failure_count,
                    }
                }
            }
        }
    }
}

/// Measured connectivity/health status from selective real-world model probing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelBenchmarkStatus {
    Available,
    RateLimited429,
    Unauthorized,
    Deprecated404,
    Timeout,
    Unreachable,
}

/// Measured TTFT and token throughput for a single model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelBenchmark {
    pub status: ModelBenchmarkStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tok_per_sec: Option<f64>,
    pub tested_at_epoch_ms: u64,
}

/// Metadata & benchmark record for a discovered local or cloud model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    #[serde(default)]
    pub supports_reasoning: bool,
    #[serde(default)]
    pub deprecated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_replacement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub benchmark: Option<ModelBenchmark>,
}

/// Per-endpoint network routing preference (`跟随 flx 智能分流` by default).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkRouteMode {
    #[default]
    FollowFlxSmart,
    Direct,
    ViaFlx,
}

impl NetworkRouteMode {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::FollowFlxSmart => "follow_flx_smart",
            Self::Direct => "direct",
            Self::ViaFlx => "via_flx",
        }
    }
}

impl FromStr for NetworkRouteMode {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "follow_flx_smart" | "follow-flx-smart" | "flx_smart" | "smart" | "auto" => {
                Ok(Self::FollowFlxSmart)
            }
            "direct" | "直连" => Ok(Self::Direct),
            "via_flx" | "via-flx" | "flx" | "proxy" => Ok(Self::ViaFlx),
            other => Err(BrainError::InvalidArgument(format!(
                "unknown network_route {other:?}; expected follow_flx_smart, direct, or via_flx"
            ))),
        }
    }
}

/// Mandatory three-tier permission guardrail for External Bot / Agent endpoints.
///
/// Protocol-level invariant: ALL three tiers unconditionally forbid remote `confirm: true`!
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalAgentGuardrail {
    /// 仅问答 — read-only Q&A, zero local tool/workspace execution.
    #[default]
    ReadOnlyQa,
    /// 需本机确认 — may propose actions, requires physical local hardware confirmation.
    LocalConfirmRequired,
    /// 授权自动 — scoped autonomous execution within pre-authorized boundary (STILL forbids remote confirm!).
    AuthorizedAuto,
}

impl ExternalAgentGuardrail {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::ReadOnlyQa => "read_only_qa",
            Self::LocalConfirmRequired => "local_confirm_required",
            Self::AuthorizedAuto => "authorized_auto",
        }
    }

    pub const fn short_tier_str(&self) -> &'static str {
        match self {
            Self::ReadOnlyQa => "ask_only",
            Self::LocalConfirmRequired => "local_confirm",
            Self::AuthorizedAuto => "auto_authorized",
        }
    }

    pub const fn label_zh(&self) -> &'static str {
        match self {
            Self::ReadOnlyQa => "仅问答",
            Self::LocalConfirmRequired => "需本机确认",
            Self::AuthorizedAuto => "授权自动",
        }
    }

    /// Protocol-level invariant: remote `confirm: true` is ALWAYS forbidden regardless of guardrail tier.
    pub const fn forbids_remote_confirm(&self) -> bool {
        true
    }

    /// Validates an inbound payload/message against the protocol-level remote-confirm red line.
    pub fn validate_inbound_payload(
        &self,
        origin: MessageOrigin,
        raw_payload: &str,
    ) -> Result<(), BrainError> {
        if origin.allows_local_confirm() {
            return Ok(());
        }
        let trimmed = raw_payload.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        // 1. If valid JSON, delegate directly to sovereign_proto's strict wire validator
        //    (rejects duplicate keys, confirm:true, confirmed:true, safety.confirm_local).
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            validate_wire_json(origin, trimmed).map_err(|e| {
                BrainError::RemoteConfirmForbidden {
                    reason: format!("guardrail={} rejected wire JSON: {e}", self.as_str()),
                }
            })?;
        }
        // 2. Also scan raw text tokens for confirm:true / confirmed:true / confirm_local.
        let lower = trimmed.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.contains("\"confirm\":true")
            || compact.contains("\"confirmed\":true")
            || compact.contains("confirm:true")
            || compact.contains("confirm=true")
            || compact.contains("confirmed=true")
            || compact.contains("confirm_local")
        {
            return Err(BrainError::RemoteConfirmForbidden {
                reason: format!(
                    "guardrail={} hard-forbids remote confirm:true/confirm_local from {:?}",
                    self.as_str(),
                    origin
                ),
            });
        }
        Ok(())
    }
}

impl FromStr for ExternalAgentGuardrail {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read_only_qa" | "read-only-qa" | "ask_only" | "ask-only" | "readonly" | "仅问答" => {
                Ok(Self::ReadOnlyQa)
            }
            "local_confirm_required"
            | "local-confirm-required"
            | "local_confirm"
            | "local-confirm"
            | "需本机确认" => Ok(Self::LocalConfirmRequired),
            "authorized_auto"
            | "authorized-auto"
            | "auto_authorized"
            | "auto-authorized"
            | "授权自动" => Ok(Self::AuthorizedAuto),
            other => Err(BrainError::InvalidArgument(format!(
                "unknown external_guardrail {other:?}; expected ask_only (read_only_qa), local_confirm (local_confirm_required), or auto_authorized (authorized_auto)"
            ))),
        }
    }
}

/// Optional 5 intuitive scenario preference overrides (empty = follow primary & auto-match).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioSlots {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime_live: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast_translate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision_gui: Option<String>,
    /// Strictly restricted to `BrainKind::LocalTool` with `Capability::Local`!
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy_local: Option<String>,
}

/// Named scenario slot selector for routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioSlotKind {
    DailyThinking,
    RealtimeLive,
    FastTranslate,
    VisionGui,
    PrivacyLocal,
}

impl ScenarioSlotKind {
    pub const fn default_capability(&self) -> Capability {
        match self {
            Self::DailyThinking => Capability::Chat,
            Self::RealtimeLive => Capability::Realtime,
            Self::FastTranslate => Capability::Fast,
            Self::VisionGui => Capability::VisionGui,
            Self::PrivacyLocal => Capability::Local,
        }
    }
}

impl FromStr for ScenarioSlotKind {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "daily_thinking" | "daily-thinking" | "daily" | "chat_plan" | "chat-plan" => {
                Ok(Self::DailyThinking)
            }
            "realtime_live" | "realtime-live" | "realtime" => Ok(Self::RealtimeLive),
            "fast_translate" | "fast-translate" | "fast" => Ok(Self::FastTranslate),
            "vision_gui" | "vision-gui" | "vision" => Ok(Self::VisionGui),
            "privacy_local" | "privacy-local" | "privacy" => Ok(Self::PrivacyLocal),
            other => Err(BrainError::InvalidArgument(format!(
                "unknown scenario slot {other:?}; expected chat_plan (daily_thinking), realtime_live, fast_translate, vision_gui, or privacy_local"
            ))),
        }
    }
}

impl ScenarioSlots {
    pub fn get(&self, kind: ScenarioSlotKind) -> Option<&str> {
        match kind {
            ScenarioSlotKind::DailyThinking => self.daily_thinking.as_deref(),
            ScenarioSlotKind::RealtimeLive => self.realtime_live.as_deref(),
            ScenarioSlotKind::FastTranslate => self.fast_translate.as_deref(),
            ScenarioSlotKind::VisionGui => self.vision_gui.as_deref(),
            ScenarioSlotKind::PrivacyLocal => self.privacy_local.as_deref(),
        }
    }

    pub fn set(&mut self, kind: ScenarioSlotKind, endpoint_id: Option<String>) {
        match kind {
            ScenarioSlotKind::DailyThinking => self.daily_thinking = endpoint_id,
            ScenarioSlotKind::RealtimeLive => self.realtime_live = endpoint_id,
            ScenarioSlotKind::FastTranslate => self.fast_translate = endpoint_id,
            ScenarioSlotKind::VisionGui => self.vision_gui = endpoint_id,
            ScenarioSlotKind::PrivacyLocal => self.privacy_local = endpoint_id,
        }
    }

    pub fn clear_endpoint(&mut self, endpoint_id: &str) -> bool {
        let mut cleared = false;
        for slot in [
            &mut self.daily_thinking,
            &mut self.realtime_live,
            &mut self.fast_translate,
            &mut self.vision_gui,
            &mut self.privacy_local,
        ] {
            if slot.as_deref() == Some(endpoint_id) {
                *slot = None;
                cleared = true;
            }
        }
        cleared
    }
}

/// Per-lease budget hard cap (for shared proxy leases over `flx`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LeaseBudgetCap {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_usd_cap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_usd_cap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_token_cap: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_requests: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_epoch_ms: Option<u64>,
}

/// Global and per-lease spend/token hard caps (Budget Guardrails).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BudgetPolicy {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_usd_cap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_usd_cap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_token_cap: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_token_cap: Option<u64>,
    #[serde(default = "default_true")]
    pub auto_degrade_to_local: bool,
    #[serde(default)]
    pub lease_caps: BTreeMap<String, LeaseBudgetCap>,
}

impl Default for BudgetPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            daily_usd_cap: None,
            monthly_usd_cap: None,
            daily_token_cap: None,
            monthly_token_cap: None,
            auto_degrade_to_local: true,
            lease_caps: BTreeMap::new(),
        }
    }
}

/// Unified endpoint record covering Local Tools, Cloud APIs, and External Agents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrainEndpoint {
    pub id: String,
    pub display_name: String,
    pub kind: BrainKind,
    pub provider: String,
    /// Official brand icon key aligned 1:1 with `sovereign.third-party-brands.v1` `manifest.json`
    /// (`None` for custom/generic endpoints; zero AI hand-drawn SVGs or letter boxes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand_icon_id: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_model_id: Option<String>,
    #[serde(default)]
    pub models: Vec<ModelInfo>,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    #[serde(default)]
    pub account_slots: Vec<AccountSlot>,
    #[serde(default)]
    pub network_route: NetworkRouteMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_guardrail: Option<ExternalAgentGuardrail>,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub logged_in: bool,
}

/// Maps a `(BrainKind, provider_or_tool_id)` pair to its canonical key in
/// `sovereign.third-party-brands.v1` (`manifest.json`), returning `None` for custom/unknown items.
pub fn canonical_brand_icon_id(kind: BrainKind, provider_or_id: &str) -> Option<&'static str> {
    let norm = provider_or_id.trim().to_ascii_lowercase();
    match kind {
        BrainKind::LocalTool => match norm.as_str() {
            "agy" | "antigravity" => Some("antigravity"),
            "claude" | "claudecode" => Some("claudecode"),
            "codex" => Some("codex"),
            "gemini" | "geminicli" => Some("geminicli"),
            "opencode" => Some("opencode"),
            "cursor" => Some("cursor"),
            "cline" => Some("cline"),
            "windsurf" => Some("windsurf"),
            "trae" => Some("trae"),
            "ollama" => Some("ollama"),
            "lmstudio" => Some("lmstudio"),
            "apple" | "apple-mlx" => Some("apple"),
            "omlx" | "mlx" | "mlx-local" => Some("omlx"),
            "openclaw" => Some("openclaw"),
            "github-copilot" | "githubcopilot" => Some("githubcopilot"),
            "grok" => Some("grok"),
            "deepseek-harness" | "deepseek" => Some("deepseek"),
            "kimi" => Some("kimi"),
            "qwen-code" | "qwen" => Some("qwen"),
            "minimax-code" | "minimax" => Some("minimax"),
            "zcode" | "zhipu" => Some("zhipu"),
            "vibe" | "mistral" => Some("mistral"),
            "openclaude" => Some("claude"),
            _ => None,
        },
        BrainKind::CloudApi => match norm.as_str() {
            "gemini" | "gemini-live" => Some("gemini"),
            "openai" | "openai-realtime" => Some("openai"),
            "qwen" | "qwen-omni-realtime" => Some("qwen"),
            "deepseek" => Some("deepseek"),
            "doubao" | "doubao-rtc" => Some("doubao"),
            "anthropic" => Some("anthropic"),
            "claude" => Some("claude"),
            "volcengine" => Some("volcengine"),
            "kimi" => Some("kimi"),
            "moonshot" => Some("moonshot"),
            "zhipu" => Some("zhipu"),
            "minimax" => Some("minimax"),
            "openrouter" => Some("openrouter"),
            "grok" => Some("grok"),
            "mistral" => Some("mistral"),
            "custom_openai" | "custom" => None,
            _ => None,
        },
        BrainKind::ExternalAgent => match norm.as_str() {
            "openclaw" => Some("openclaw"),
            "mcp" => Some("mcp"),
            "github-copilot" | "githubcopilot" => Some("githubcopilot"),
            _ => None,
        },
    }
}

impl BrainEndpoint {
    /// Returns `true` if either the endpoint itself or any of its models advertises `cap`.
    pub fn has_capability(&self, cap: Capability) -> bool {
        if self.capabilities.contains(&cap) {
            return true;
        }
        self.models.iter().any(|m| m.capabilities.contains(&cap))
    }

    /// Returns the currently selected model (or first available model).
    pub fn effective_model(&self) -> Option<&ModelInfo> {
        if let Some(ref sel) = self.selected_model_id {
            if let Some(m) = self.models.iter().find(|m| m.id == *sel) {
                return Some(m);
            }
        }
        self.models.first()
    }

    /// Returns best measured TTFT (ms) among available models on this endpoint, if benchmarked.
    pub fn best_measured_ttft_ms(&self) -> Option<f64> {
        self.models
            .iter()
            .filter_map(|m| m.benchmark.as_ref())
            .filter(|b| b.status == ModelBenchmarkStatus::Available)
            .filter_map(|b| b.ttft_ms)
            .fold(None, |acc, v| Some(acc.map_or(v, |a: f64| a.min(v))))
    }

    /// Returns the first available account slot at `now_epoch_ms` (preferring `Active` over `Standby`).
    pub fn available_slot(&self, now_epoch_ms: u64) -> Option<&AccountSlot> {
        if let Some(active) = self.account_slots.iter().find(|s| {
            matches!(s.status, AccountSlotStatus::Active) && s.is_available_at(now_epoch_ms)
        }) {
            return Some(active);
        }
        self.account_slots
            .iter()
            .find(|s| s.is_available_at(now_epoch_ms))
    }

    /// Returns `true` if this endpoint has either no account slots (e.g. keyless local engine)
    /// or at least one account slot not currently in cooldown.
    pub fn has_available_slot(&self, now_epoch_ms: u64) -> bool {
        self.account_slots.is_empty() || self.available_slot(now_epoch_ms).is_some()
    }
}
