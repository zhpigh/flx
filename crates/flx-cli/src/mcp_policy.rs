//! Open Access MCP per-capability ACL policy, risk-level enforcement (`read`/`write`/`danger`),
//! kernel AI ceiling guardrails, and defensive secret redaction.

use std::collections::{BTreeMap, HashMap};

use flx_core::cjson as json;
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;

pub use crate::mcp_catalog::{
    RiskLevel, TOOL_CATALOG_META, ToolMeta, canonical_tool_id, lookup_tool_meta,
};

/// Global AI permission ceiling matching `flx-design.html` (`deny_all | read_only | ask_approval | full_access`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalPermMode {
    DenyAll,
    ReadOnly,
    AskApproval,
    FullAccess,
}

impl GlobalPermMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "deny_all" | "deny-all" => Ok(Self::DenyAll),
            "read_only" | "read-only" => Ok(Self::ReadOnly),
            "ask_approval" | "ask-approval" => Ok(Self::AskApproval),
            "full_access" | "full-access" => Ok(Self::FullAccess),
            other => Err(format!("invalid global_perm '{other}'")),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DenyAll => "deny_all",
            Self::ReadOnly => "read_only",
            Self::AskApproval => "ask_approval",
            Self::FullAccess => "full_access",
        }
    }
}

/// Runtime Open Access ACL + timeout policy enforced on every MCP call (stdio & HTTP).
#[derive(Debug, Clone)]
pub struct McpPolicy {
    pub global_perm: GlobalPermMode,
    pub enforce_default_acl: bool,
    pub overrides: HashMap<String, bool>,
    pub timeout_sec: u64,
}

impl McpPolicy {
    /// Backward-compatible stdio mode: kernel guardrails always active, explicit disables respected.
    pub fn stdio_compat() -> Self {
        Self {
            global_perm: GlobalPermMode::FullAccess,
            enforce_default_acl: false,
            overrides: HashMap::new(),
            timeout_sec: 30,
        }
    }

    /// Strict V1 Open Access default used for HTTP MCP and `--strict-acl`.
    pub fn open_access_default() -> Self {
        Self {
            global_perm: GlobalPermMode::AskApproval,
            enforce_default_acl: true,
            overrides: HashMap::new(),
            timeout_sec: 30,
        }
    }

    pub fn from_cli_args(args: &crate::args::McpArgs) -> Result<Self, String> {
        let mut policy = if args.http_listen.is_some() || args.strict_acl {
            Self::open_access_default()
        } else {
            Self::stdio_compat()
        };
        if let Some(ref raw) = args.global_perm {
            policy.global_perm = GlobalPermMode::parse(raw)?;
            policy.enforce_default_acl = true;
        }
        policy.timeout_sec = args.timeout_sec;
        for t in &args.disable_tools {
            policy
                .overrides
                .insert(canonical_tool_id(t).to_string(), false);
        }
        for t in &args.enable_tools {
            policy
                .overrides
                .insert(canonical_tool_id(t).to_string(), true);
        }
        Ok(policy)
    }

    pub fn is_tool_enabled(&self, meta: &ToolMeta) -> bool {
        if let Some(&ov) = self.overrides.get(meta.id) {
            return ov;
        }
        if self.enforce_default_acl {
            meta.default_enabled
        } else {
            true
        }
    }

    /// Enforce per-capability ACL, risk level ceiling, and kernel AI self-elevation prohibition.
    pub fn authorize(
        &self,
        raw_name: &str,
        args: &Value,
        locale_pref: &str,
    ) -> Result<&'static ToolMeta, Box<ResponseEnvelope>> {
        let Some(meta) = lookup_tool_meta(raw_name) else {
            return Err(Box::new(policy_error(
                ResponseCode::InvalidArgument,
                MessageKey::ErrInvalidArgument,
                raw_name,
                "unknown",
                "unknown_tool",
                locale_pref,
            )));
        };

        // Kernel guardrail: AI MUST NEVER elevate its own permission ceiling or modify Open Access ACLs.
        if (meta.id == "flx_config_set" || meta.id == "flx_config_reset")
            && is_protected_ceiling_key(args)
        {
            return Err(Box::new(policy_error(
                ResponseCode::Unauthorized,
                MessageKey::ErrUnauthorized,
                meta.id,
                meta.risk.as_str(),
                "ai_cannot_elevate_permission_ceiling",
                locale_pref,
            )));
        }

        // Kernel guardrail: reject untrusted_external on high-risk danger operations.
        if meta.risk == RiskLevel::Danger
            && args
                .get("trust")
                .and_then(Value::as_str)
                .is_some_and(|t| t == "untrusted_external")
        {
            return Err(Box::new(policy_error(
                ResponseCode::Unauthorized,
                MessageKey::ErrUnauthorized,
                meta.id,
                meta.risk.as_str(),
                "untrusted_external_denied_danger_tool",
                locale_pref,
            )));
        }

        if !self.is_tool_enabled(meta) {
            return Err(Box::new(policy_error(
                ResponseCode::Unauthorized,
                MessageKey::ErrUnauthorized,
                meta.id,
                meta.risk.as_str(),
                "capability_disabled_by_acl",
                locale_pref,
            )));
        }

        let allowed_by_global = match self.global_perm {
            GlobalPermMode::DenyAll => false,
            GlobalPermMode::ReadOnly => meta.risk == RiskLevel::Read,
            GlobalPermMode::AskApproval | GlobalPermMode::FullAccess => true,
        };
        if !allowed_by_global {
            return Err(Box::new(policy_error(
                ResponseCode::Unauthorized,
                MessageKey::ErrUnauthorized,
                meta.id,
                meta.risk.as_str(),
                "denied_by_global_permission_level",
                locale_pref,
            )));
        }
        Ok(meta)
    }
}

fn is_protected_ceiling_key(args: &Value) -> bool {
    let Some(key) = args.get("key").and_then(Value::as_str) else {
        return false;
    };
    let lower = key.trim().to_ascii_lowercase();
    const PROTECTED_PREFIXES: &[&str] = &[
        "open_access",
        "permissions",
        "mcp.",
        "acl.",
        "ai_permission",
        "global_perm",
        "guardrail",
        "security.ceiling",
    ];
    PROTECTED_PREFIXES.iter().any(|p| lower.starts_with(p))
}

fn policy_error(
    code: ResponseCode,
    message_key: MessageKey,
    tool: &str,
    risk_level: &str,
    reason: &str,
    locale_pref: &str,
) -> ResponseEnvelope {
    ResponseEnvelope::build(
        &LocaleCatalog::new(),
        locale_pref,
        EnvelopeInput {
            ok: false,
            code,
            step_id: Some("mcp.acl".to_string()),
            retryable: false,
            facts: json!({
                "tool": tool,
                "risk_level": risk_level,
                "reason": reason
            }),
            message_key,
            params: params(&[("field", tool)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(format!("{tool}: {reason}")),
        },
    )
}

/// Recursively scrub any plaintext secret fields before emitting an MCP response.
pub fn redact_sensitive_json(val: &mut Value) {
    match val {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if is_secret_field_name(k) && !v.is_null() {
                    *v = Value::String("[REDACTED]".to_string());
                } else {
                    redact_sensitive_json(v);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_sensitive_json(item);
            }
        }
        _ => {}
    }
}

fn is_secret_field_name(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "api_key"
            | "apikey"
            | "secret"
            | "secret_key"
            | "password"
            | "passphrase"
            | "private_key"
            | "access_token"
            | "refresh_token"
            | "auth_token"
            | "bearer_token"
            | "authorization"
            | "cookie"
            | "set-cookie"
    ) || lower.ends_with("_api_key")
        || lower.ends_with("_secret")
        || lower.ends_with("_password")
        || lower.ends_with("_private_key")
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn tool_catalog_has_exact_62_unique_capabilities() {
        assert_eq!(TOOL_CATALOG_META.len(), 62);
        let ids: HashSet<&str> = TOOL_CATALOG_META.iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), 62);
    }

    #[test]
    fn secret_redactor_scrubs_nested_keys_and_preserves_safe_fields() {
        let mut v = json!({
            "mode": "rule",
            "api_key": "sk-plaintext-1234",
            "nested": json!({ "provider_secret": "top-secret", "model": "gemini" })
        });
        redact_sensitive_json(&mut v);
        assert_eq!(v["mode"], "rule");
        assert_eq!(v["api_key"], "[REDACTED]");
        assert_eq!(v["nested"]["provider_secret"], "[REDACTED]");
        assert_eq!(v["nested"]["model"], "gemini");
    }
}
