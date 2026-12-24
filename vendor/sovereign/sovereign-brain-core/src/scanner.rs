//! Local Harness CLI & Local Model Engine discovery + warm short-session pool.
//!
//! Absorbs `mgo`'s canonical `harness_specs.json` (all 43 harnesses) verbatim with zero
//! heavy dependencies, validates executables safely (hard-rejecting `/tmp` binaries), detects
//! login/ready state non-intrusively without popping windows or logging secrets, probes
//! strictly loopback local engines (Ollama `:11434`, LM Studio `:1234`, MLX local `:8080`)
//! and local GGUF/MLX caches, and sorts installed + logged-in tools first.

use crate::cloud::{
    infer_model_capabilities, infer_supports_reasoning, is_loopback_url, validate_model_name,
};
use crate::store::is_tmp_path;
use crate::types::{
    canonical_brand_icon_id, is_external_assistant_provider, AccountSlot, AccountSlotStatus,
    BrainEndpoint, BrainKind, Capability, ExternalAgentGuardrail, ModelInfo, NetworkRouteMode,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const HARNESS_SPECS_RAW_JSON: &str = include_str!("harness_specs.json");

/// Prerequisite package manager kind (100% compatible with `mgo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrereqKind {
    Npm,
    Brew,
    Pip,
    Curl,
    DirectApp,
}

/// Install launch mode (100% compatible with `mgo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallLaunchMode {
    Terminal,
    Url,
}

/// MCP config location descriptor (100% compatible with `mgo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HarnessMcpConfig {
    ClaudeDual,
    CodexToml,
    CliBridge {
        rel_path: String,
    },
    Json {
        rel_path: String,
        top_key: String,
        fallback_read_rel_path: Option<String>,
    },
}

/// CLI execution style descriptor (100% compatible with `mgo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HarnessExecStyle {
    Claude,
    Codex,
    Gemini,
    Agy,
    OpenCode,
    PromptFlag {
        prompt_flag: String,
        model_flag: Option<String>,
        extra_args: Vec<String>,
    },
    Subcommand {
        subcommand: String,
        prompt_flag: Option<String>,
        model_flag: Option<String>,
        extra_args: Vec<String>,
    },
    NotExecutable,
}

/// Canonical harness CLI specification absorbed verbatim from `mgo/crates/mgo-daemon/src/harness_specs.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSpec {
    pub id: String,
    pub name: String,
    pub binary: String,
    pub alt_binaries: Vec<String>,
    pub install_command: String,
    pub install_url: String,
    pub prereq: PrereqKind,
    pub launch_mode: InstallLaunchMode,
    pub login_hint: String,
    pub mcp_config: HarnessMcpConfig,
    pub exec_style: HarnessExecStyle,
    pub auth_env_vars: Vec<String>,
    pub auth_marker_files: Vec<String>,
    pub accepts_generic_provider_env: bool,
    /// Official brand icon key aligned with `sovereign.third-party-brands.v1` `manifest.json`.
    pub brand_icon_id: Option<String>,
    /// Native config directory environment variable for multi-account sandbox isolation.
    pub config_dir_env: Option<String>,
}

impl HarnessSpec {
    /// Returns authentic, non-empty selectable models for this harness CLI.
    pub fn default_models(&self) -> Vec<ModelInfo> {
        default_harness_models(&self.id)
    }

    /// Returns the concrete default model ID for this harness CLI (guaranteed non-empty).
    pub fn default_model_id(&self) -> String {
        self.default_models()
            .into_iter()
            .next()
            .map(|m| m.id)
            .unwrap_or_else(|| "claude-sonnet-4-5".to_string())
    }
}

fn build_harness_model_info(provider: &str, model_id: &str) -> ModelInfo {
    ModelInfo {
        id: model_id.to_string(),
        display_name: model_id.to_string(),
        capabilities: infer_model_capabilities(provider, model_id),
        supports_reasoning: infer_supports_reasoning(provider, model_id),
        deprecated: false,
        suggested_replacement: None,
        benchmark: None,
    }
}

/// Returns authentic, non-empty concrete selectable models for any Local Harness CLI or Local Engine.
///
/// Guarantees ZERO installed/ready Local Harness CLI or Local Engine ever yields `models: []`.
pub fn default_harness_models(harness_id: &str) -> Vec<ModelInfo> {
    let norm = harness_id.trim().to_ascii_lowercase();
    let ids = match norm.as_str() {
        "agy" | "antigravity" => "gemini-4-neon|gemini-2.5-pro|claude-sonnet-4-5",
        "claude" | "claude_code" | "claudecode" => {
            "claude-sonnet-4-5|claude-opus-4-1|claude-haiku-4-5"
        }
        "codex" => "gpt-5.3-codex|gpt-5.2-codex|o4-mini",
        "gemini" | "gemini_cli" | "geminicli" => "gemini-2.5-pro|gemini-2.5-flash",
        "grok" => "grok-3|grok-3-mini",
        "deepseek-harness" | "deepseek" => "deepseek-reasoner|deepseek-chat",
        "qwen-code" | "qwen" => "qwen3-coder-plus|qwen-plus|qwen-max",
        "kimi" => "kimi-k2|moonshot-v1-auto",
        "minimax-code" | "minimax" => "MiniMax-M1|MiniMax-Text-01",
        "zcode" | "zhipu" => "glm-4.5|glm-4-plus",
        "vibe" | "mistral" => "devstral-medium|mistral-large-latest",
        "github-copilot" | "githubcopilot" => "claude-sonnet-4-5|gpt-4.1|o4-mini",
        "openclaude" => "claude-sonnet-4-5|claude-haiku-4-5",
        "ollama" => "qwen3:8b|llama3.2:3b",
        "lmstudio" | "lm_studio" => "qwen2.5-7b-instruct|llama-3.2-3b-instruct",
        "mlx-local" | "mlx" | "omlx" | "apple-mlx" => "qwen2.5-7b-instruct-mlx",
        _ => "claude-sonnet-4-5|gpt-5.2-codex|gemini-2.5-pro",
    };

    ids.split('|')
        .map(|mid| build_harness_model_info(&norm, mid))
        .collect()
}

fn read_small_config_text(path: &Path) -> Option<String> {
    const MAX_CFG_BYTES: u64 = 64 * 1024;
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_CFG_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn push_discovered_model_id(
    provider: &str,
    raw_id: &str,
    seen: &mut HashSet<String>,
    out: &mut Vec<ModelInfo>,
) {
    let trimmed = raw_id.trim();
    // Strip optional "provider/" prefix (e.g. OpenCode "anthropic/claude-sonnet-4-5").
    let candidate = trimmed
        .rsplit_once('/')
        .map(|(_, tail)| tail)
        .unwrap_or(trimmed);
    if let Ok(valid) = validate_model_name(candidate) {
        if seen.insert(valid.clone()) {
            out.push(build_harness_model_info(provider, &valid));
        }
    }
}

/// Discovers selectable models for a Local Harness CLI by inspecting bounded local config files
/// (read-only, symlink-safe, zero secrets logged) and merging curated authentic defaults so the
/// returned list is ALWAYS non-empty.
pub fn discover_harness_models(harness_id: &str, home: Option<&Path>) -> Vec<ModelInfo> {
    let norm = harness_id.trim().to_ascii_lowercase();
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    if let Some(h) = home {
        match norm.as_str() {
            "opencode" => {
                if let Some(text) =
                    read_small_config_text(&h.join(".config/opencode/opencode.json"))
                {
                    if let Ok(val) = serde_json::from_str::<Value>(&text) {
                        if let Some(m) = val.get("model").and_then(Value::as_str) {
                            push_discovered_model_id(&norm, m, &mut seen, &mut out);
                        }
                        if let Some(small) = val.get("small_model").and_then(Value::as_str) {
                            push_discovered_model_id(&norm, small, &mut seen, &mut out);
                        }
                        if let Some(providers) = val.get("provider").and_then(Value::as_object) {
                            for pval in providers.values() {
                                if let Some(models_obj) =
                                    pval.get("models").and_then(Value::as_object)
                                {
                                    for mid in models_obj.keys().take(16) {
                                        push_discovered_model_id(&norm, mid, &mut seen, &mut out);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "codex" => {
                if let Some(text) = read_small_config_text(&h.join(".codex/config.toml")) {
                    for line in text.lines() {
                        let trimmed = line.trim();
                        if let Some(rest) = trimmed.strip_prefix("model") {
                            let rest = rest.trim_start();
                            if let Some(after_eq) = rest.strip_prefix('=') {
                                let raw_val = after_eq.trim().trim_matches('"').trim_matches('\'');
                                push_discovered_model_id(&norm, raw_val, &mut seen, &mut out);
                            }
                        }
                    }
                }
            }
            "claude" | "claude_code" | "claudecode" => {
                if let Some(text) = read_small_config_text(&h.join(".claude/settings.json")) {
                    if let Ok(val) = serde_json::from_str::<Value>(&text) {
                        if let Some(m) = val.get("model").and_then(Value::as_str) {
                            push_discovered_model_id(&norm, m, &mut seen, &mut out);
                        }
                    }
                }
            }
            "gemini" | "gemini_cli" | "geminicli" => {
                if let Some(text) = read_small_config_text(&h.join(".gemini/settings.json")) {
                    if let Ok(val) = serde_json::from_str::<Value>(&text) {
                        for key in ["model", "selectedModel"] {
                            if let Some(m) = val.get(key).and_then(Value::as_str) {
                                push_discovered_model_id(&norm, m, &mut seen, &mut out);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    for model in default_harness_models(&norm) {
        if seen.insert(model.id.clone()) {
            out.push(model);
        }
    }
    out
}

/// Strips engineering suffixes like trailing `" CLI"` or `" Harness"` from harness display names
/// while preserving canonical machine IDs (`codex`, `gemini`, `claude`, `deepseek-harness`, ...)
/// for storage compatibility.
pub fn clean_brand_display_name(raw: &str) -> String {
    let mut cur = raw.trim();
    loop {
        let mut stripped = None;
        for suffix in [" cli", " harness"] {
            if cur.len() > suffix.len()
                && cur[cur.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
            {
                let base = cur[..cur.len() - suffix.len()].trim_end();
                if !base.is_empty() {
                    stripped = Some(base);
                    break;
                }
            }
        }
        if let Some(next) = stripped {
            cur = next;
        } else {
            break;
        }
    }
    cur.to_string()
}

/// Returns the canonical static list of all 43+ local AI harness specs.
pub fn harness_specs() -> &'static [HarnessSpec] {
    static SPECS: OnceLock<Vec<HarnessSpec>> = OnceLock::new();
    SPECS.get_or_init(|| {
        let arr: Vec<Value> = serde_json::from_str(HARNESS_SPECS_RAW_JSON)
            .expect("valid embedded harness_specs.json");
        let s = |v: &Value, k: &str| -> String {
            v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
        };
        let sv = |v: &Value, k: &str| -> Vec<String> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(ToString::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let os = |v: &Value, k: &str| -> Option<String> {
            v.get(k).and_then(Value::as_str).map(ToString::to_string)
        };

        arr.into_iter()
            .map(|v| {
                let id = s(&v, "id");
                let prereq = match v.get("pr").and_then(Value::as_str).unwrap_or("") {
                    "npm" => PrereqKind::Npm,
                    "brew" => PrereqKind::Brew,
                    "pip" => PrereqKind::Pip,
                    "curl" => PrereqKind::Curl,
                    _ => PrereqKind::DirectApp,
                };
                let launch_mode = match v.get("lm").and_then(Value::as_str).unwrap_or("") {
                    "terminal" => InstallLaunchMode::Terminal,
                    _ => InstallLaunchMode::Url,
                };
                let mv = &v["mcp"];
                let mcp_config = match mv.get("k").and_then(Value::as_str).unwrap_or("") {
                    "claude_dual" => HarnessMcpConfig::ClaudeDual,
                    "codex_toml" => HarnessMcpConfig::CodexToml,
                    "cli_bridge" => HarnessMcpConfig::CliBridge {
                        rel_path: s(mv, "rel_path"),
                    },
                    _ => HarnessMcpConfig::Json {
                        rel_path: s(mv, "rel_path"),
                        top_key: s(mv, "top_key"),
                        fallback_read_rel_path: os(mv, "fallback"),
                    },
                };
                let ev = &v["ex"];
                let exec_style = match ev.get("k").and_then(Value::as_str).unwrap_or("") {
                    "claude" => HarnessExecStyle::Claude,
                    "codex" => HarnessExecStyle::Codex,
                    "gemini" => HarnessExecStyle::Gemini,
                    "agy" => HarnessExecStyle::Agy,
                    "opencode" => HarnessExecStyle::OpenCode,
                    "prompt_flag" => HarnessExecStyle::PromptFlag {
                        prompt_flag: s(ev, "pf"),
                        model_flag: os(ev, "mf"),
                        extra_args: sv(ev, "ea"),
                    },
                    "subcommand" => HarnessExecStyle::Subcommand {
                        subcommand: s(ev, "sc"),
                        prompt_flag: os(ev, "pf"),
                        model_flag: os(ev, "mf"),
                        extra_args: sv(ev, "ea"),
                    },
                    _ => HarnessExecStyle::NotExecutable,
                };
                let brand_icon_id =
                    canonical_brand_icon_id(BrainKind::LocalTool, &id).map(ToString::to_string);
                let config_dir_env = default_config_dir_env(&id).map(ToString::to_string);
                HarnessSpec {
                    id,
                    name: clean_brand_display_name(&s(&v, "name")),
                    binary: s(&v, "bin"),
                    alt_binaries: sv(&v, "alt"),
                    install_command: s(&v, "ic"),
                    install_url: s(&v, "iu"),
                    prereq,
                    launch_mode,
                    login_hint: s(&v, "lh"),
                    mcp_config,
                    exec_style,
                    auth_env_vars: sv(&v, "env"),
                    auth_marker_files: sv(&v, "mk"),
                    accepts_generic_provider_env: v
                        .get("gp")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    brand_icon_id,
                    config_dir_env,
                }
            })
            .collect()
    })
}

/// Returns the official native config directory env var used for multi-account sandbox isolation.
pub fn default_config_dir_env(harness_id: &str) -> Option<&'static str> {
    match harness_id.trim().to_ascii_lowercase().as_str() {
        "claude" => Some("CLAUDE_CONFIG_DIR"),
        "codex" => Some("CODEX_HOME"),
        "gemini" => Some("GEMINI_CLI_HOME"),
        "agy" => Some("ANTIGRAVITY_CONFIG_DIR"),
        "opencode" => Some("XDG_CONFIG_HOME"),
        _ => None,
    }
}

/// Discovered local CLI harness status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredHarness {
    pub id: String,
    pub name: String,
    pub brand_icon_id: Option<String>,
    pub binary: String,
    pub installed: bool,
    pub logged_in: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir_env: Option<String>,
    pub install_command: String,
    pub install_url: String,
    pub login_hint: String,
}

/// Discovered local model engine (Ollama / LM Studio / MLX Local) status + downloaded models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscoveredLocalEngine {
    pub id: String,
    pub name: String,
    pub brand_icon_id: Option<String>,
    pub base_url: String,
    pub running: bool,
    pub models: Vec<ModelInfo>,
}

/// Complete read-only local discovery report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalScanReport {
    pub ready_count: usize,
    pub installed_count: usize,
    pub total_harnesses: usize,
    pub harnesses: Vec<DiscoveredHarness>,
    pub engines: Vec<DiscoveredLocalEngine>,
    pub cached_local_models: Vec<ModelInfo>,
}

/// Configurable options for deterministic & isolated local scanning.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub home_dir: Option<PathBuf>,
    pub search_dirs: Option<Vec<PathBuf>>,
    pub check_app_bundles: bool,
    pub probe_timeout: Duration,
    pub ollama_url: String,
    pub lmstudio_url: String,
    pub mlx_url: String,
    pub cache_dirs: Option<Vec<PathBuf>>,
    pub env_override: Option<BTreeMap<String, String>>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            home_dir: env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            search_dirs: None,
            check_app_bundles: true,
            probe_timeout: Duration::from_millis(200),
            ollama_url: "http://127.0.0.1:11434".to_string(),
            lmstudio_url: "http://127.0.0.1:1234".to_string(),
            mlx_url: "http://127.0.0.1:8080".to_string(),
            cache_dirs: None,
            env_override: None,
        }
    }
}

/// Local Harness CLI + Local Model Engine scanner.
pub struct LocalScanner;

impl LocalScanner {
    /// Scans the current host with default safe options (fast, read-only, zero GUI popups).
    pub fn scan_default() -> LocalScanReport {
        Self::scan_with_options(&ScanOptions::default())
    }

    /// Scans local CLI harnesses, loopback model engines, and local GGUF/MLX caches.
    pub fn scan_with_options(opts: &ScanOptions) -> LocalScanReport {
        let home = opts.home_dir.as_deref();
        let search_dirs = match opts.search_dirs {
            Some(ref explicit) => explicit.clone(),
            None => default_harness_search_dirs(home),
        };

        let env_has = |name: &str| -> bool {
            if let Some(ref map) = opts.env_override {
                map.get(name).is_some_and(|v| !v.trim().is_empty())
            } else {
                env::var_os(name).is_some_and(|v| !v.is_empty())
            }
        };

        let mut harnesses = Vec::with_capacity(harness_specs().len());
        for spec in harness_specs() {
            let found_path =
                resolve_safe_harness_binary(spec, &search_dirs, home, opts.check_app_bundles);
            let installed = found_path.is_some();
            let logged_in = if installed {
                detect_harness_auth(spec, home, &env_has)
            } else {
                false
            };
            harnesses.push(DiscoveredHarness {
                id: spec.id.clone(),
                name: spec.name.clone(),
                brand_icon_id: spec.brand_icon_id.clone(),
                binary: spec.binary.clone(),
                installed,
                logged_in,
                binary_path: found_path.map(|p| p.display().to_string()),
                config_dir_env: spec.config_dir_env.clone(),
                install_command: spec.install_command.clone(),
                install_url: spec.install_url.clone(),
                login_hint: spec.login_hint.clone(),
            });
        }

        // Canonical sort: installed + logged-in first -> installed not logged-in -> uninstalled at bottom.
        harnesses.sort_unstable_by(|a, b| {
            let tier = |h: &DiscoveredHarness| -> u8 {
                if h.installed && h.logged_in {
                    0
                } else if h.installed {
                    1
                } else {
                    2
                }
            };
            tier(a)
                .cmp(&tier(b))
                .then_with(|| flagship_rank(&a.id).cmp(&flagship_rank(&b.id)))
                .then_with(|| a.name.cmp(&b.name))
        });

        let engines = vec![
            probe_ollama_engine(&opts.ollama_url, opts.probe_timeout),
            probe_openai_local_engine(
                "lmstudio",
                "LM Studio",
                canonical_brand_icon_id(BrainKind::LocalTool, "lmstudio"),
                &opts.lmstudio_url,
                opts.probe_timeout,
            ),
            probe_openai_local_engine(
                "mlx-local",
                "MLX",
                canonical_brand_icon_id(BrainKind::LocalTool, "omlx"),
                &opts.mlx_url,
                opts.probe_timeout,
            ),
        ];

        let cache_dirs = match opts.cache_dirs {
            Some(ref explicit) => explicit.clone(),
            None => default_local_model_cache_dirs(home),
        };
        let cached_local_models = scan_local_model_caches(&cache_dirs);

        let ready_count = harnesses
            .iter()
            .filter(|h| h.installed && h.logged_in)
            .count()
            + engines.iter().filter(|e| e.running).count();
        let installed_count = harnesses.iter().filter(|h| h.installed).count();

        LocalScanReport {
            ready_count,
            installed_count,
            total_harnesses: harnesses.len(),
            harnesses,
            engines,
            cached_local_models,
        }
    }

    /// Converts ready/installed items from a [`LocalScanReport`] into [`BrainEndpoint`] records
    /// suitable for persisting into `brains.json` without overwriting user cloud configs.
    ///
    /// - Strictly classifies `openclaw`, `orca`, and external bots as [`BrainKind::ExternalAgent`]
    ///   with mandatory [`ExternalAgentGuardrail::ReadOnlyQa`], NEVER as `LocalTool`.
    /// - Always populates authentic, non-empty `models` and a concrete `selected_model_id` on
    ///   every installed/ready Local Harness CLI and Local Model Engine.
    pub fn report_to_endpoints(report: &LocalScanReport) -> Vec<BrainEndpoint> {
        Self::report_to_endpoints_with_home(report, None)
    }

    /// Like [`LocalScanner::report_to_endpoints`], plus bounded read-only local config discovery
    /// under `home` (e.g. OpenCode/Codex/Claude/Gemini user-selected models).
    pub fn report_to_endpoints_with_home(
        report: &LocalScanReport,
        home: Option<&Path>,
    ) -> Vec<BrainEndpoint> {
        let mut out = Vec::new();
        for h in &report.harnesses {
            if !h.installed {
                continue;
            }
            if is_external_assistant_provider(&h.id) {
                let models = discover_harness_models(&h.id, home);
                let selected_model_id = models.first().map(|m| m.id.clone());
                out.push(BrainEndpoint {
                    id: format!("ext-{}", h.id),
                    display_name: clean_brand_display_name(&h.name),
                    kind: BrainKind::ExternalAgent,
                    provider: h.id.clone(),
                    brand_icon_id: canonical_brand_icon_id(BrainKind::ExternalAgent, &h.id)
                        .map(ToString::to_string)
                        .or_else(|| h.brand_icon_id.clone()),
                    enabled: h.logged_in,
                    base_url: None,
                    binary_path: h.binary_path.clone(),
                    selected_model_id,
                    models,
                    capabilities: vec![Capability::Chat, Capability::Delegate],
                    account_slots: Vec::new(),
                    network_route: NetworkRouteMode::FollowFlxSmart,
                    external_guardrail: Some(ExternalAgentGuardrail::ReadOnlyQa),
                    installed: h.installed,
                    logged_in: h.logged_in,
                });
                continue;
            }

            let models = discover_harness_models(&h.id, home);
            let selected_model_id = models.first().map(|m| m.id.clone());
            let mut capabilities = vec![Capability::Chat, Capability::Fast, Capability::Delegate];
            for m in &models {
                for c in &m.capabilities {
                    if !capabilities.contains(c) {
                        capabilities.push(*c);
                    }
                }
            }

            let slot = AccountSlot {
                slot_id: "slot-default".to_string(),
                label: "默认账号".to_string(),
                config_dir_env: h.config_dir_env.clone(),
                config_dir_path: None,
                vault_key_ref: None,
                status: AccountSlotStatus::Active,
                failure_count: 0,
                last_used_epoch_ms: None,
            };
            out.push(BrainEndpoint {
                id: format!("local-cli-{}", h.id),
                display_name: clean_brand_display_name(&h.name),
                kind: BrainKind::LocalTool,
                provider: h.id.clone(),
                brand_icon_id: h.brand_icon_id.clone(),
                enabled: h.logged_in,
                base_url: None,
                binary_path: h.binary_path.clone(),
                selected_model_id,
                models,
                capabilities,
                account_slots: vec![slot],
                network_route: NetworkRouteMode::FollowFlxSmart,
                external_guardrail: None,
                installed: h.installed,
                logged_in: h.logged_in,
            });
        }
        for e in &report.engines {
            let mut models = e.models.clone();
            if e.id == "mlx-local" && !report.cached_local_models.is_empty() {
                let mut seen: HashSet<String> = models.iter().map(|m| m.id.clone()).collect();
                for cached in &report.cached_local_models {
                    if seen.insert(cached.id.clone()) {
                        models.push(cached.clone());
                    }
                }
            }
            if !e.running && models.is_empty() {
                continue;
            }
            if models.is_empty() {
                models = default_harness_models(&e.id);
            }
            let mut caps = vec![Capability::Local, Capability::Chat];
            for m in &models {
                for c in &m.capabilities {
                    if !caps.contains(c) {
                        caps.push(*c);
                    }
                }
            }
            out.push(BrainEndpoint {
                id: format!("local-engine-{}", e.id),
                display_name: clean_brand_display_name(&e.name),
                kind: BrainKind::LocalTool,
                provider: e.id.clone(),
                brand_icon_id: e.brand_icon_id.clone(),
                enabled: e.running || !models.is_empty(),
                base_url: Some(e.base_url.clone()),
                binary_path: None,
                selected_model_id: models.first().map(|m| m.id.clone()),
                models,
                capabilities: caps,
                account_slots: Vec::new(),
                network_route: NetworkRouteMode::Direct,
                external_guardrail: None,
                installed: e.running || !report.cached_local_models.is_empty(),
                logged_in: e.running || !report.cached_local_models.is_empty(),
            });
        }
        out
    }
}

fn flagship_rank(id: &str) -> u8 {
    match id {
        "agy" => 0,
        "claude" => 1,
        "codex" => 2,
        "gemini" => 3,
        "opencode" => 4,
        "cursor" => 5,
        "cline" => 6,
        "windsurf" => 7,
        "trae" => 8,
        "openclaw" => 9,
        _ => 100,
    }
}

fn default_harness_search_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut raw_dirs = Vec::new();
    if let Some(path_var) = env::var_os("PATH") {
        raw_dirs.extend(env::split_paths(&path_var));
    }
    if let Some(h) = home {
        raw_dirs.push(h.join(".local/bin"));
        raw_dirs.push(h.join(".npm-global/bin"));
        raw_dirs.push(h.join(".cargo/bin"));
        raw_dirs.push(h.join(".volta/bin"));
        raw_dirs.push(h.join(".bun/bin"));
        raw_dirs.push(h.join("bin"));
        raw_dirs.push(h.join(".opencode/bin"));
        raw_dirs.push(h.join(".grok/bin"));
        raw_dirs.push(h.join(".asdf/shims"));
        raw_dirs.push(h.join(".pyenv/shims"));
    }
    raw_dirs.push(PathBuf::from("/opt/homebrew/bin"));
    raw_dirs.push(PathBuf::from("/usr/local/bin"));
    raw_dirs.push(PathBuf::from(
        "/Applications/Antigravity.app/Contents/Resources/app/bin",
    ));
    raw_dirs.push(PathBuf::from(
        "/Applications/Cursor.app/Contents/Resources/app/bin",
    ));
    raw_dirs.push(PathBuf::from(
        "/Applications/Windsurf.app/Contents/Resources/app/bin",
    ));

    let mut seen = HashSet::with_capacity(raw_dirs.len());
    let mut out = Vec::with_capacity(raw_dirs.len());
    for dir in raw_dirs {
        if !dir.as_os_str().is_empty() && seen.insert(dir.clone()) && dir.is_dir() {
            out.push(dir);
        }
    }
    out
}

/// Validates that `path` is a real executable file AND does NOT reside under `/tmp` or `/private/tmp`.
pub fn is_safe_executable(path: &Path) -> bool {
    if is_tmp_path(path) {
        return false;
    }
    if let Ok(canon) = fs::canonicalize(path) {
        if is_tmp_path(&canon) {
            return false;
        }
    }
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn resolve_binary_in_dirs(binary: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    if binary.trim().is_empty() || binary.contains('/') || binary.contains("..") {
        return None;
    }
    for dir in dirs {
        let cand = dir.join(binary);
        if is_safe_executable(&cand) {
            return Some(cand);
        }
    }
    None
}

fn resolve_safe_harness_binary(
    spec: &HarnessSpec,
    dirs: &[PathBuf],
    home: Option<&Path>,
    check_app_bundles: bool,
) -> Option<PathBuf> {
    if let Some(found) = resolve_binary_in_dirs(&spec.binary, dirs) {
        return Some(found);
    }
    for alt in &spec.alt_binaries {
        if let Some(found) = resolve_binary_in_dirs(alt, dirs) {
            return Some(found);
        }
    }
    if check_app_bundles {
        let app_name = match spec.binary.as_str() {
            "agy" => Some("Antigravity.app"),
            "cursor" => Some("Cursor.app"),
            "windsurf" => Some("Windsurf.app"),
            _ => None,
        };
        if let Some(app) = app_name {
            let mut candidates = vec![PathBuf::from("/Applications").join(app)];
            if let Some(h) = home {
                candidates.push(h.join("Applications").join(app));
            }
            for cand in candidates {
                if cand.is_dir() && !is_tmp_path(&cand) {
                    return Some(cand);
                }
            }
        }
    }
    None
}

/// Strictly read-only, symlink-safe check for non-empty auth marker file or dir.
/// NEVER reads, copies, returns, or logs secret values.
fn is_non_empty_auth_marker(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return false;
    }
    if meta.is_dir() {
        return fs::read_dir(path)
            .ok()
            .and_then(|mut it| it.next())
            .is_some();
    }
    meta.is_file() && meta.len() > 0
}

fn detect_harness_auth<F>(spec: &HarnessSpec, home: Option<&Path>, env_has: &F) -> bool
where
    F: Fn(&str) -> bool,
{
    let any_provider_env = || {
        env_has("ANTHROPIC_API_KEY")
            || env_has("ANTHROPIC_AUTH_TOKEN")
            || env_has("OPENAI_API_KEY")
            || env_has("GEMINI_API_KEY")
            || env_has("GOOGLE_API_KEY")
            || env_has("DEEPSEEK_API_KEY")
            || env_has("OPENROUTER_API_KEY")
            || env_has("XAI_API_KEY")
    };

    if spec.auth_env_vars.iter().any(|v| env_has(v)) {
        return true;
    }
    if spec.accepts_generic_provider_env && any_provider_env() {
        return true;
    }

    let Some(h) = home else {
        return false;
    };

    if spec
        .auth_marker_files
        .iter()
        .any(|rel| is_non_empty_auth_marker(&h.join(rel)))
    {
        return true;
    }

    // Extra macOS/Linux app-session markers matching `mgo` (read-only existence check only).
    match spec.id.as_str() {
        "claude" => {
            is_non_empty_auth_marker(&h.join(".claude.json"))
                || is_non_empty_auth_marker(&h.join(".claude/settings.json"))
        }
        "codex" => is_non_empty_auth_marker(&h.join(".codex/config.toml")),
        "gemini" => is_non_empty_auth_marker(&h.join(".gemini/settings.json")),
        "agy" => "\
.gemini/oauth_creds.json|\
.gemini/antigravity/auth.json|\
.gemini/antigravity/credentials.json|\
.gemini/antigravity/oauth_creds.json|\
.gemini/antigravity/session.json|\
.gemini/antigravity/user_settings.pb|\
Library/Application Support/Antigravity/User/globalStorage/state.vscdb|\
Library/Application Support/Antigravity/Preferences|\
Library/Application Support/Antigravity/Local State|\
Library/Application Support/Antigravity/auth.json|\
.config/antigravity/auth.json|\
.config/Antigravity/auth.json"
            .split('|')
            .any(|rel| is_non_empty_auth_marker(&h.join(rel))),
        "opencode" => is_non_empty_auth_marker(&h.join(".config/opencode/opencode.json")),
        "cursor" => {
            is_non_empty_auth_marker(
                &h.join("Library/Application Support/Cursor/User/globalStorage/state.vscdb"),
            ) || is_non_empty_auth_marker(&h.join(".config/Cursor/User/globalStorage/state.vscdb"))
        }
        "windsurf" => {
            is_non_empty_auth_marker(
                &h.join("Library/Application Support/Windsurf/User/globalStorage/state.vscdb"),
            ) || is_non_empty_auth_marker(
                &h.join(".config/Windsurf/User/globalStorage/state.vscdb"),
            )
        }
        _ => false,
    }
}

// ============================================================================
// Strictly Loopback Local Model Engine Probes (Ollama / LM Studio / MLX)
// ============================================================================

fn loopback_http_get(base_url: &str, path: &str, timeout: Duration) -> Option<String> {
    if !is_loopback_url(base_url) {
        return None;
    }
    let rest = base_url.trim().strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let addr: SocketAddr = authority
        .to_socket_addrs()
        .ok()?
        .find(|a| a.ip().is_loopback())?;

    let mut stream = TcpStream::connect_timeout(&addr, timeout).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {authority}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;

    let mut raw = Vec::with_capacity(4096);
    stream.take(512 * 1024).read_to_end(&mut raw).ok()?;
    let sep = find_bytes(&raw, b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..sep]);
    let body = &raw[sep + 4..];
    let status_line = head.lines().next()?;
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())?;
    if !(200..300).contains(&code) {
        return None;
    }
    Some(decode_possible_chunked(&head, body))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn decode_possible_chunked(head: &str, body: &[u8]) -> String {
    let is_chunked = head.lines().any(|l| {
        l.to_ascii_lowercase().starts_with("transfer-encoding:")
            && l.to_ascii_lowercase().contains("chunked")
    });
    if !is_chunked {
        return String::from_utf8_lossy(body).into_owned();
    }
    let mut out = Vec::with_capacity(body.len());
    let mut rest = body;
    while let Some(crlf_pos) = find_bytes(rest, b"\r\n") {
        let size_line_bytes = &rest[..crlf_pos];
        let after_size = &rest[crlf_pos + 2..];
        let Ok(size_line) = std::str::from_utf8(size_line_bytes) else {
            break;
        };
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(sz) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        if sz == 0 || after_size.len() < sz {
            break;
        }
        out.extend_from_slice(&after_size[..sz]);
        let trailing = &after_size[sz..];
        rest = trailing.strip_prefix(b"\r\n").unwrap_or(trailing);
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn probe_ollama_engine(base_url: &str, timeout: Duration) -> DiscoveredLocalEngine {
    let brand_icon_id =
        canonical_brand_icon_id(BrainKind::LocalTool, "ollama").map(ToString::to_string);
    let Some(body) = loopback_http_get(base_url, "/api/tags", timeout) else {
        return DiscoveredLocalEngine {
            id: "ollama".to_string(),
            name: "Ollama".to_string(),
            brand_icon_id,
            base_url: base_url.to_string(),
            running: false,
            models: Vec::new(),
        };
    };

    let mut models = Vec::new();
    if let Ok(val) = serde_json::from_str::<Value>(&body) {
        if let Some(arr) = val.get("models").and_then(Value::as_array) {
            for item in arr {
                let Some(name) = item
                    .get("name")
                    .or_else(|| item.get("model"))
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let clean = name.trim();
                if clean.is_empty() {
                    continue;
                }
                models.push(build_harness_model_info("ollama", clean));
            }
        }
    }

    DiscoveredLocalEngine {
        id: "ollama".to_string(),
        name: "Ollama".to_string(),
        brand_icon_id,
        base_url: base_url.to_string(),
        running: true,
        models,
    }
}

fn probe_openai_local_engine(
    id: &str,
    name: &str,
    brand_icon_id: Option<&str>,
    base_url: &str,
    timeout: Duration,
) -> DiscoveredLocalEngine {
    let icon = brand_icon_id.map(ToString::to_string);
    let Some(body) = loopback_http_get(base_url, "/v1/models", timeout) else {
        return DiscoveredLocalEngine {
            id: id.to_string(),
            name: name.to_string(),
            brand_icon_id: icon,
            base_url: base_url.to_string(),
            running: false,
            models: Vec::new(),
        };
    };

    let mut models = Vec::new();
    if let Ok(val) = serde_json::from_str::<Value>(&body) {
        if let Some(arr) = val.get("data").and_then(Value::as_array) {
            for item in arr {
                let Some(mid) = item.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let clean = mid.trim();
                if clean.is_empty() {
                    continue;
                }
                models.push(build_harness_model_info(id, clean));
            }
        }
    }

    DiscoveredLocalEngine {
        id: id.to_string(),
        name: name.to_string(),
        brand_icon_id: icon,
        base_url: base_url.to_string(),
        running: true,
        models,
    }
}

fn default_local_model_cache_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let Some(h) = home else {
        return Vec::new();
    };
    vec![
        h.join(".cache/lm-studio/models"),
        h.join(".lmstudio/models"),
        h.join(".cache/huggingface/hub"),
    ]
}

/// Fast bounded shallow scan of local GGUF & MLX model cache directories.
pub fn scan_local_model_caches(dirs: &[PathBuf]) -> Vec<ModelInfo> {
    const MAX_FOUND: usize = 64;
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for root in dirs {
        if out.len() >= MAX_FOUND || !root.is_dir() {
            continue;
        }
        scan_cache_dir_shallow(root, 0, &mut seen, &mut out, MAX_FOUND);
    }
    out
}

fn scan_cache_dir_shallow(
    dir: &Path,
    depth: usize,
    seen: &mut HashSet<String>,
    out: &mut Vec<ModelInfo>,
    max_found: usize,
) {
    if depth > 3 || out.len() >= max_found {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten().take(128) {
        if out.len() >= max_found {
            break;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if ft.is_file() && name.to_ascii_lowercase().ends_with(".gguf") {
            let model_id = name
                .trim_end_matches(".gguf")
                .trim_end_matches(".GGUF")
                .to_string();
            if !model_id.is_empty() && seen.insert(model_id.clone()) {
                out.push(build_harness_model_info("mlx-local", &model_id));
            }
        } else if ft.is_dir() {
            if let Some(rest) = name.strip_prefix("models--") {
                let lower = rest.to_ascii_lowercase();
                if lower.contains("mlx") || lower.contains("gguf") {
                    let display = rest.replace("--", "/");
                    if seen.insert(display.clone()) {
                        out.push(build_harness_model_info("mlx-local", &display));
                    }
                    continue;
                }
            }
            scan_cache_dir_shallow(&path, depth + 1, seen, out, max_found);
        }
    }
}

// ============================================================================
// CliSessionPool (Warm Short-Session Metadata Pool with Idle & Turn Reaping)
// ============================================================================

/// Warm short-session metadata entry keyed by `(tool_id, slot_id)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliSessionEntry {
    pub session_id: String,
    pub tool_id: String,
    pub slot_id: String,
    pub working_dir: String,
    pub created_at_epoch_ms: u64,
    pub last_used_epoch_ms: u64,
    pub turn_count: u32,
}

/// Lightweight warm short-session pool reducing 2-5s CLI cold-start latency while auto-reaping
/// idle or turn-capped sessions to prevent context bloat & token burn.
#[derive(Debug, Clone)]
pub struct CliSessionPool {
    idle_ttl_ms: u64,
    max_turns: u32,
    next_seq: u64,
    sessions: BTreeMap<(String, String), CliSessionEntry>,
}

impl Default for CliSessionPool {
    fn default() -> Self {
        Self::new(5 * 60 * 1000, 12)
    }
}

impl CliSessionPool {
    pub fn new(idle_ttl_ms: u64, max_turns: u32) -> Self {
        Self {
            idle_ttl_ms: idle_ttl_ms.max(1000),
            max_turns: max_turns.max(1),
            next_seq: 1,
            sessions: BTreeMap::new(),
        }
    }

    /// Acquires a warm session for `(tool_id, slot_id)` if still within TTL & turn budget,
    /// otherwise allocates a fresh session entry.
    pub fn acquire_or_create(
        &mut self,
        tool_id: &str,
        slot_id: &str,
        working_dir: &str,
        now_epoch_ms: u64,
    ) -> (CliSessionEntry, bool) {
        let key = (tool_id.to_string(), slot_id.to_string());
        if let Some(existing) = self.sessions.get_mut(&key) {
            let idle_ms = now_epoch_ms.saturating_sub(existing.last_used_epoch_ms);
            if idle_ms < self.idle_ttl_ms
                && existing.turn_count < self.max_turns
                && existing.working_dir == working_dir
            {
                existing.last_used_epoch_ms = now_epoch_ms;
                existing.turn_count = existing.turn_count.saturating_add(1);
                return (existing.clone(), true);
            }
        }

        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        let entry = CliSessionEntry {
            session_id: format!("sess-{tool_id}-{slot_id}-{seq}"),
            tool_id: tool_id.to_string(),
            slot_id: slot_id.to_string(),
            working_dir: working_dir.to_string(),
            created_at_epoch_ms: now_epoch_ms,
            last_used_epoch_ms: now_epoch_ms,
            turn_count: 1,
        };
        self.sessions.insert(key, entry.clone());
        (entry, false)
    }

    /// Reaps all idle sessions past `idle_ttl_ms` or at/above `max_turns`, returning reaped entries.
    pub fn reap_idle(&mut self, now_epoch_ms: u64) -> Vec<CliSessionEntry> {
        let mut reaped = Vec::new();
        let keys_to_remove: Vec<(String, String)> = self
            .sessions
            .iter()
            .filter(|(_, entry)| {
                let idle_ms = now_epoch_ms.saturating_sub(entry.last_used_epoch_ms);
                idle_ms >= self.idle_ttl_ms || entry.turn_count >= self.max_turns
            })
            .map(|(k, _)| k.clone())
            .collect();

        for k in keys_to_remove {
            if let Some(entry) = self.sessions.remove(&k) {
                reaped.push(entry);
            }
        }
        reaped
    }

    pub fn release(&mut self, tool_id: &str, slot_id: &str) -> Option<CliSessionEntry> {
        self.sessions
            .remove(&(tool_id.to_string(), slot_id.to_string()))
    }

    pub fn active_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn snapshot(&self) -> Vec<CliSessionEntry> {
        self.sessions.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_possible_chunked_reassembles_multibyte_utf8_across_chunk_boundaries() {
        let payload = "{\"models\":[{\"name\":\"通义千问模型🚀\"}]}";
        let bytes = payload.as_bytes();
        // Split right through the middle of multi-byte CJK (3-byte) and emoji (4-byte) sequences
        let mut chunked = Vec::new();
        for piece in bytes.chunks(2) {
            chunked.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
            chunked.extend_from_slice(piece);
            chunked.extend_from_slice(b"\r\n");
        }
        chunked.extend_from_slice(b"0\r\n\r\n");

        let head =
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/json";
        let decoded = decode_possible_chunked(head, &chunked);
        assert_eq!(decoded, payload);
    }

    #[test]
    fn decode_possible_chunked_passthrough_non_chunked_utf8() {
        let payload = "{\"models\":[{\"name\":\"qwen3:8b · 本地\"}]}";
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json";
        let decoded = decode_possible_chunked(head, payload.as_bytes());
        assert_eq!(decoded, payload);
    }

    #[test]
    fn harness_specs_strip_cli_suffix_from_brand_display_names() {
        let specs = harness_specs();
        let codex = specs.iter().find(|s| s.id == "codex").expect("codex spec");
        assert_eq!(codex.name, "Codex");
        let gemini = specs
            .iter()
            .find(|s| s.id == "gemini")
            .expect("gemini spec");
        assert_eq!(gemini.name, "Gemini");
        let claude = specs
            .iter()
            .find(|s| s.id == "claude")
            .expect("claude spec");
        assert_eq!(claude.name, "Claude Code");
        let deepseek = specs
            .iter()
            .find(|s| s.id == "deepseek-harness")
            .expect("deepseek-harness spec");
        assert_eq!(deepseek.name, "DeepSeek");
        assert_eq!(clean_brand_display_name("Claude Code CLI"), "Claude Code");
        assert_eq!(clean_brand_display_name("DeepSeek Harness"), "DeepSeek");
        for spec in specs {
            assert!(
                !spec.name.to_ascii_lowercase().ends_with(" cli")
                    && !spec.name.to_ascii_lowercase().ends_with(" harness"),
                "harness spec `{}` leaked CLI/Harness suffix in display name: {}",
                spec.id,
                spec.name
            );
            assert!(
                !spec.default_models().is_empty(),
                "harness spec `{}` must have non-empty default selectable models",
                spec.id
            );
        }
    }

    #[test]
    fn installed_harnesses_and_engines_have_non_empty_models_and_openclaw_is_external_agent() {
        let base = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(".cache")
            .join(format!("sv-scanner-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let safe_bin = base.join("bin");
        let fake_home = base.join("home");
        let cache_dir = base.join("cache");
        fs::create_dir_all(&safe_bin).unwrap();
        fs::create_dir_all(&fake_home).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();

        // Install agy, claude, codex, gemini, opencode, and openclaw binaries
        for bin in ["agy", "claude", "codex", "gemini", "opencode", "openclaw"] {
            let p = safe_bin.join(bin);
            fs::write(&p, b"#!/bin/sh\necho ok\n").unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Auth markers & opencode local config model discovery
        fs::create_dir_all(fake_home.join(".claude")).unwrap();
        fs::write(
            fake_home.join(".claude/.credentials.json"),
            r#"{"ok":true}"#,
        )
        .unwrap();
        fs::create_dir_all(fake_home.join(".codex")).unwrap();
        fs::write(fake_home.join(".codex/auth.json"), r#"{"ok":true}"#).unwrap();
        fs::create_dir_all(fake_home.join(".gemini/antigravity")).unwrap();
        fs::write(
            fake_home.join(".gemini/antigravity/auth.json"),
            r#"{"ok":true}"#,
        )
        .unwrap();
        fs::write(fake_home.join(".gemini/oauth_creds.json"), r#"{"ok":true}"#).unwrap();
        fs::create_dir_all(fake_home.join(".config/opencode")).unwrap();
        fs::write(
            fake_home.join(".config/opencode/opencode.json"),
            r#"{"model":"anthropic/claude-opus-4-1"}"#,
        )
        .unwrap();
        fs::create_dir_all(fake_home.join(".openclaw")).unwrap();
        fs::write(fake_home.join(".openclaw/openclaw.json"), r#"{"ok":true}"#).unwrap();
        // Local GGUF cache
        fs::write(cache_dir.join("qwen3-8b-q4.gguf"), b"gguf").unwrap();

        let opts = ScanOptions {
            home_dir: Some(fake_home.clone()),
            search_dirs: Some(vec![safe_bin]),
            check_app_bundles: false,
            probe_timeout: Duration::from_millis(100),
            ollama_url: "http://127.0.0.1:1".to_string(),
            lmstudio_url: "http://127.0.0.1:1".to_string(),
            mlx_url: "http://127.0.0.1:1".to_string(),
            cache_dirs: Some(vec![cache_dir]),
            env_override: Some(BTreeMap::new()),
        };

        let report = LocalScanner::scan_with_options(&opts);
        let endpoints = LocalScanner::report_to_endpoints_with_home(&report, Some(&fake_home));

        // Verify every flagship LocalTool has authentic non-empty models and valid selected_model_id
        for (id, expected_first) in [
            ("local-cli-agy", "gemini-4-neon"),
            ("local-cli-claude", "claude-sonnet-4-5"),
            ("local-cli-codex", "gpt-5.3-codex"),
            ("local-cli-gemini", "gemini-2.5-pro"),
            ("local-cli-opencode", "claude-opus-4-1"),
        ] {
            let ep = endpoints
                .iter()
                .find(|e| e.id == id)
                .unwrap_or_else(|| panic!("missing endpoint {id}"));
            assert_eq!(ep.kind, BrainKind::LocalTool);
            assert!(
                !ep.models.is_empty(),
                "endpoint {id} MUST NOT have empty models"
            );
            assert_eq!(ep.selected_model_id.as_deref(), Some(expected_first));
            assert!(
                ep.models.iter().any(|m| m.id == expected_first),
                "selected_model_id must exist inside models for {id}"
            );
        }

        // OpenClaw MUST be strictly classified as ExternalAgent, NEVER LocalTool!
        let openclaw = endpoints
            .iter()
            .find(|e| e.provider == "openclaw")
            .expect("openclaw discovered");
        assert_eq!(openclaw.kind, BrainKind::ExternalAgent);
        assert_eq!(
            openclaw.external_guardrail,
            Some(ExternalAgentGuardrail::ReadOnlyQa)
        );
        assert!(endpoints.iter().all(|e| e.id != "local-cli-openclaw"));

        // Local MLX/GGUF cache automatically surfaces as local-engine-mlx-local with non-empty models
        let mlx = endpoints
            .iter()
            .find(|e| e.id == "local-engine-mlx-local")
            .expect("cached local GGUF surfaced on mlx-local");
        assert!(mlx.models.iter().any(|m| m.id == "qwen3-8b-q4"));
        assert!(mlx.has_capability(Capability::Local));

        let _ = fs::remove_dir_all(&base);
    }
}
