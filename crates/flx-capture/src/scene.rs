use std::net::IpAddr;

use flx_core::RoutingMode;
use serde::{Deserialize, Serialize};

/// Network transport interface category used for scene detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    Wifi,
    Ethernet,
    Cellular,
    Vpn,
    Unknown,
}

impl InterfaceKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "wifi" | "wi-fi" | "wlan" => Self::Wifi,
            "ethernet" | "lan" | "wired" => Self::Ethernet,
            "cellular" | "lte" | "5g" => Self::Cellular,
            "vpn" | "utun" | "tun" => Self::Vpn,
            _ => Self::Unknown,
        }
    }
}

/// Snapshot of the host's current network environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkContext {
    pub ssid: Option<String>,
    pub interface: InterfaceKind,
    pub gateway_ip: Option<IpAddr>,
}

/// Declarative scene rule mapping a Wi-Fi SSID / interface to a routing mode and optional outbound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneRule {
    pub id: String,
    pub name: String,
    pub match_ssid: Option<String>,
    pub match_interface: Option<InterfaceKind>,
    pub target_mode: RoutingMode,
    pub target_outbound: Option<String>,
    pub priority: i32,
}

impl SceneRule {
    fn matches(&self, ctx: &NetworkContext) -> bool {
        if let Some(ref expected_ssid) = self.match_ssid {
            match &ctx.ssid {
                Some(actual) if actual.eq_ignore_ascii_case(expected_ssid) => {}
                _ => return false,
            }
        }
        if let Some(expected_if) = self.match_interface
            && ctx.interface != expected_if
        {
            return false;
        }
        true
    }
}

/// Outcome of evaluating a `NetworkContext` against `SceneManager`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneTransition {
    pub active_scene_id: String,
    pub active_scene_name: String,
    pub target_mode: RoutingMode,
    pub target_outbound: Option<String>,
    pub changed: bool,
}

/// Read-only status view of `SceneManager`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneStatus {
    pub active_scene_id: Option<String>,
    pub active_mode: RoutingMode,
    pub last_context: Option<NetworkContext>,
    pub rule_count: usize,
}

/// Automatic network-environment policy switcher (e.g., Home Wi-Fi -> Direct, Office -> Rule, Cafe -> Global).
#[derive(Debug, Clone)]
pub struct SceneManager {
    rules: Vec<SceneRule>,
    default_mode: RoutingMode,
    active_scene_id: Option<String>,
    active_mode: RoutingMode,
    last_context: Option<NetworkContext>,
}

impl Default for SceneManager {
    fn default() -> Self {
        Self::new(RoutingMode::Rule, Self::default_rules())
    }
}

impl SceneManager {
    pub fn new(default_mode: RoutingMode, mut rules: Vec<SceneRule>) -> Self {
        flx_core::compact_sort_by(&mut rules, |a, b| {
            b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id))
        });
        Self {
            rules,
            default_mode,
            active_scene_id: None,
            active_mode: default_mode,
            last_context: None,
        }
    }

    pub fn default_rules() -> Vec<SceneRule> {
        vec![
            SceneRule {
                id: "scene_trusted_lan".to_string(),
                name: "Trusted Home/Office Ethernet".to_string(),
                match_ssid: None,
                match_interface: Some(InterfaceKind::Ethernet),
                target_mode: RoutingMode::Rule,
                target_outbound: None,
                priority: 10,
            },
            SceneRule {
                id: "scene_public_wifi".to_string(),
                name: "Public Cafe Wi-Fi".to_string(),
                match_ssid: Some("CafeFreeWiFi".to_string()),
                match_interface: Some(InterfaceKind::Wifi),
                target_mode: RoutingMode::Global,
                target_outbound: None,
                priority: 100,
            },
            SceneRule {
                id: "scene_home_direct".to_string(),
                name: "Home Direct Wi-Fi".to_string(),
                match_ssid: Some("HomeDirect".to_string()),
                match_interface: Some(InterfaceKind::Wifi),
                target_mode: RoutingMode::Direct,
                target_outbound: Some("direct".to_string()),
                priority: 90,
            },
        ]
    }

    pub fn add_rule(&mut self, rule: SceneRule) {
        self.rules.retain(|r| r.id != rule.id);
        self.rules.push(rule);
        flx_core::compact_sort_by(&mut self.rules, |a, b| {
            b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id))
        });
    }

    /// Evaluate the current network context and compute whether a policy transition is needed.
    pub fn evaluate(&mut self, ctx: NetworkContext) -> SceneTransition {
        let matched = self.rules.iter().find(|r| r.matches(&ctx));
        let (scene_id, scene_name, target_mode, target_outbound) = match matched {
            Some(rule) => (
                rule.id.clone(),
                rule.name.clone(),
                rule.target_mode,
                rule.target_outbound.clone(),
            ),
            None => (
                "scene_default".to_string(),
                "Default Policy".to_string(),
                self.default_mode,
                None,
            ),
        };
        let changed = self.active_scene_id.as_deref() != Some(scene_id.as_str())
            || self.active_mode != target_mode;
        self.active_scene_id = Some(scene_id.clone());
        self.active_mode = target_mode;
        self.last_context = Some(ctx);

        SceneTransition {
            active_scene_id: scene_id,
            active_scene_name: scene_name,
            target_mode,
            target_outbound,
            changed,
        }
    }

    pub fn status(&self) -> SceneStatus {
        SceneStatus {
            active_scene_id: self.active_scene_id.clone(),
            active_mode: self.active_mode,
            last_context: self.last_context.clone(),
            rule_count: self.rules.len(),
        }
    }
}
