//! Per-node exclusive routing policy (`NodePolicy`) & 4-layer attribution (`MatchedLayer`).
//!
//! Enforces RSI #06 (L-017) zero-trust deserialization: wire views (`MatchedLayer`,
//! `NodePolicyView`) derive `Serialize` only, while untrusted RPC input enters exclusively
//! through `UntrustedNodePolicyDto`.

use serde::{Deserialize, Serialize};

use crate::config::is_reserved_outbound_name;
use crate::routing::rules_store::{
    UntrustedConditionDto, UserRuleCondition, UserRuleConditionView,
};
use crate::safety::GuardrailError;

/// Maximum number of per-node policies stored in `rules.json` (OOM/DoS guard).
pub const MAX_NODE_POLICIES: usize = 128;

/// Maximum number of conditions allowed per `allow_only` or `direct_bypass` list on a single node.
pub const MAX_NODE_POLICY_CONDITIONS: usize = 64;

/// Maximum number of persistent fine-grained user rules stored in `rules.json`.
pub const MAX_USER_RULES: usize = 512;

/// Transparent 4-layer routing decision attribution (RSI #06 Serialize-only wire enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchedLayer {
    AntiSelfLockout,
    NodePolicy,
    UserRule,
    GlobalDefault,
}

impl MatchedLayer {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AntiSelfLockout => "anti_self_lockout",
            Self::NodePolicy => "node_policy",
            Self::UserRule => "user_rule",
            Self::GlobalDefault => "global_default",
        }
    }
}

/// Per-node routing mode override applied when that specific node is the selected outbound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodePolicyMode {
    #[default]
    FollowGlobal,
    ForceGlobal,
    RuleOnly,
}

impl NodePolicyMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FollowGlobal => "follow_global",
            Self::ForceGlobal => "force_global",
            Self::RuleOnly => "rule_only",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, GuardrailError> {
        let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
        match norm.as_str() {
            "" | "follow_global" | "follow" => Ok(Self::FollowGlobal),
            "force_global" | "global" => Ok(Self::ForceGlobal),
            "rule_only" | "rule" => Ok(Self::RuleOnly),
            other => Err(GuardrailError::invalid_argument(
                "node_policy.mode_override",
                &format!(
                    "unsupported mode_override '{other}' (expected follow_global, force_global, or rule_only)"
                ),
            )),
        }
    }
}

/// Persistent per-node exclusive routing policy keyed by `node_name` in `rules.json`.
///
/// An empty policy (`FollowGlobal` with empty `allow_only` and `direct_bypass`) completely
/// follows the global mode and user rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodePolicy {
    #[serde(default)]
    pub mode_override: NodePolicyMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow_only: Vec<UserRuleCondition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct_bypass: Vec<UserRuleCondition>,
}

impl NodePolicy {
    /// Returns `true` when this policy has no effective overrides (equivalent to following global).
    pub fn is_empty(&self) -> bool {
        self.mode_override == NodePolicyMode::FollowGlobal
            && self.allow_only.is_empty()
            && self.direct_bypass.is_empty()
    }

    /// Build an RSI #06 Serialize-only wire view for `rules.list` / `rules.set`.
    pub fn to_view(&self, node_name: &str) -> NodePolicyView {
        NodePolicyView {
            node_name: node_name.to_string(),
            mode_override: self.mode_override,
            allow_only: self
                .allow_only
                .iter()
                .map(UserRuleCondition::to_view)
                .collect(),
            direct_bypass: self
                .direct_bypass
                .iter()
                .map(UserRuleCondition::to_view)
                .collect(),
        }
    }
}

/// Read-only wire view of a per-node exclusive policy (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodePolicyView {
    pub node_name: String,
    pub mode_override: NodePolicyMode,
    pub allow_only: Vec<UserRuleConditionView>,
    pub direct_bypass: Vec<UserRuleConditionView>,
}

/// Untrusted JSON ingress DTO for per-node policy mutation (L-017 zero-trust boundary).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UntrustedNodePolicyDto {
    #[serde(default)]
    pub mode_override: Option<String>,
    #[serde(default)]
    pub allow_only: Vec<UntrustedConditionDto>,
    #[serde(default)]
    pub direct_bypass: Vec<UntrustedConditionDto>,
}

impl UntrustedNodePolicyDto {
    /// Parse directly from `&serde_json::Value` without monomorphizing `serde_json::from_value`.
    #[inline(never)]
    pub fn from_json_value(v: &serde_json::Value) -> Result<Self, GuardrailError> {
        let obj = crate::JsonObj::from_value(v, false)?;
        let parse_conds = |key: &str| -> Result<Vec<UntrustedConditionDto>, GuardrailError> {
            match obj.get(key) {
                None | Some(serde_json::Value::Null) => Ok(Vec::new()),
                Some(serde_json::Value::Array(arr)) => arr
                    .iter()
                    .map(UntrustedConditionDto::from_json_value)
                    .collect(),
                Some(_) => Err(GuardrailError::invalid_argument(
                    key,
                    "expected condition array",
                )),
            }
        };
        Ok(Self {
            mode_override: obj.opt_str("mode_override")?,
            allow_only: parse_conds("allow_only")?,
            direct_bypass: parse_conds("direct_bypass")?,
        })
    }

    /// Strictly validate and canonicalize untrusted input into a safe `NodePolicy`.
    pub fn into_validated(self) -> Result<NodePolicy, GuardrailError> {
        if self.allow_only.len() > MAX_NODE_POLICY_CONDITIONS {
            return Err(GuardrailError::invalid_argument(
                "node_policy.allow_only",
                &format!("allow_only exceeds limit of {MAX_NODE_POLICY_CONDITIONS} conditions"),
            ));
        }
        if self.direct_bypass.len() > MAX_NODE_POLICY_CONDITIONS {
            return Err(GuardrailError::invalid_argument(
                "node_policy.direct_bypass",
                &format!("direct_bypass exceeds limit of {MAX_NODE_POLICY_CONDITIONS} conditions"),
            ));
        }
        let mode_override = match self.mode_override.as_deref() {
            Some(raw) => NodePolicyMode::parse(raw)?,
            None => NodePolicyMode::FollowGlobal,
        };
        let mut allow_only = Vec::with_capacity(self.allow_only.len());
        for cond in self.allow_only {
            allow_only.push(cond.into_validated()?);
        }
        let mut direct_bypass = Vec::with_capacity(self.direct_bypass.len());
        for cond in self.direct_bypass {
            direct_bypass.push(cond.into_validated()?);
        }
        Ok(NodePolicy {
            mode_override,
            allow_only,
            direct_bypass,
        })
    }
}

/// Validate a `node_name` key for per-node policies (non-empty, printable, <= 128 bytes,
/// and never reserved `direct` or `reject`).
pub fn validate_node_policy_name(raw: &str) -> Result<String, GuardrailError> {
    if raw.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "node_name",
            "node_name must not contain control characters",
        ));
    }
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(GuardrailError::invalid_argument(
            "node_name",
            "node_name must be a non-empty printable string (<= 128 bytes)",
        ));
    }
    if is_reserved_outbound_name(&trimmed) {
        return Err(GuardrailError::invalid_argument(
            "node_name",
            "per-node policy cannot target reserved outbound 'direct' or 'reject'",
        ));
    }
    Ok(trimmed)
}
