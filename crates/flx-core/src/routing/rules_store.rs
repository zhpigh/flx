//! Independent user fine-grained rules model, untrusted DTO validation (L-017), and atomic persistence.
//!
//! User rules are stored independently from subscription nodes (`rules.json`) so refetching or
//! replacing a subscription NEVER wipes out user routing rules.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{
    ConfigError, LoadRecoveryMeta, backup_path_for, sanitize_control_text,
    write_atomic_restricted_file,
};
use crate::host::extract_canonical_host;
use crate::routing::region::PolicyTarget;
use crate::routing::service_packs::lookup_service_pack;
use crate::routing::trie::IpCidr;
use crate::routing::{RouteRule, RuleExpr};
use crate::safety::GuardrailError;

/// Fine-grained rule matching condition (4 zero-regex matcher classes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UserRuleCondition {
    ServicePack {
        id: String,
    },
    AppProcess {
        name_or_bundle: String,
        #[serde(default = "default_true")]
        include_children: bool,
    },
    DomainSuffix {
        domain: String,
    },
    IpCidr {
        cidr: String,
    },
}

const fn default_true() -> bool {
    true
}

impl UserRuleCondition {
    pub fn to_rule_expr(&self) -> RuleExpr {
        match self {
            Self::ServicePack { id } => RuleExpr::ServicePack(id.clone()),
            Self::AppProcess {
                name_or_bundle,
                include_children,
            } => RuleExpr::AppProcess {
                name_or_bundle: name_or_bundle.clone(),
                include_children: *include_children,
            },
            Self::DomainSuffix { domain } => RuleExpr::DomainSuffix(domain.clone()),
            Self::IpCidr { cidr } => RuleExpr::IpCidr(cidr.clone()),
        }
    }

    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::ServicePack { .. } => "service_pack",
            Self::AppProcess { .. } => "app_process",
            Self::DomainSuffix { .. } => "domain_suffix",
            Self::IpCidr { .. } => "ip_cidr",
        }
    }

    pub fn value_summary(&self) -> String {
        match self {
            Self::ServicePack { id } => id.clone(),
            Self::AppProcess { name_or_bundle, .. } => name_or_bundle.clone(),
            Self::DomainSuffix { domain } => domain.clone(),
            Self::IpCidr { cidr } => cidr.clone(),
        }
    }

    pub fn include_children(&self) -> Option<bool> {
        match self {
            Self::AppProcess {
                include_children, ..
            } => Some(*include_children),
            _ => None,
        }
    }
}

/// Persistent user routing rule stored independently from subscription feeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserRouteRule {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub condition: UserRuleCondition,
    pub outbound: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl UserRouteRule {
    pub fn to_route_rule(&self) -> RouteRule {
        RouteRule {
            id: self.id.clone(),
            expr: self.condition.to_rule_expr(),
            outbound: self.outbound.clone(),
        }
    }

    pub fn to_view(&self) -> UserRuleView {
        UserRuleView {
            id: self.id.clone(),
            enabled: self.enabled,
            condition_type: self.condition.kind_str().to_string(),
            condition_value: self.condition.value_summary(),
            include_children: self.condition.include_children(),
            outbound: self.outbound.clone(),
            note: self.note.clone(),
        }
    }
}

/// Read-only wire view of a user rule returned by `rules.list` / `rules.set` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UserRuleView {
    pub id: String,
    pub enabled: bool,
    pub condition_type: String,
    pub condition_value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_children: Option<bool>,
    pub outbound: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Untrusted JSON ingress DTO for `rules.set` condition validation (L-017 zero-trust boundary).
#[derive(Debug, Clone, Deserialize)]
pub struct UntrustedConditionDto {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub cidr: Option<String>,
    #[serde(default)]
    pub name_or_bundle: Option<String>,
    #[serde(default)]
    pub include_children: Option<bool>,
}

impl UntrustedConditionDto {
    /// Validate and canonicalize untrusted input into a safe `UserRuleCondition`.
    /// Automatically strips full URL schemes/paths/queries for `domain_suffix` inputs!
    pub fn into_validated(self) -> Result<UserRuleCondition, GuardrailError> {
        let kind = self.kind.trim().to_ascii_lowercase().replace('-', "_");
        match kind.as_str() {
            "service_pack" | "service" => {
                let raw = self
                    .id
                    .or(self.value)
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                let pack = lookup_service_pack(&raw).ok_or_else(|| {
                    GuardrailError::invalid_argument(
                        "condition.id",
                        &format!("unknown service pack '{raw}'"),
                    )
                })?;
                Ok(UserRuleCondition::ServicePack {
                    id: pack.id.to_string(),
                })
            }
            "app_process" | "app" | "process" => {
                let raw = self
                    .name_or_bundle
                    .or(self.value)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if raw.is_empty() || raw.len() > 256 || raw.chars().any(char::is_control) {
                    return Err(GuardrailError::invalid_argument(
                        "condition.name_or_bundle",
                        "app/process name must be a non-empty printable string",
                    ));
                }
                Ok(UserRuleCondition::AppProcess {
                    name_or_bundle: raw,
                    include_children: self.include_children.unwrap_or(true),
                })
            }
            "domain_suffix" | "domain" => {
                let raw = self
                    .domain
                    .or(self.value)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if raw.is_empty() {
                    return Err(GuardrailError::invalid_argument(
                        "condition.domain",
                        "domain cannot be empty",
                    ));
                }
                // Strip leading wildcard/dot (`*.example.com` or `.example.com`) before canonical host extraction.
                let cleaned_input = raw
                    .trim_start_matches("*.")
                    .trim_start_matches('.')
                    .to_string();
                let host = extract_canonical_host(&cleaned_input)?;
                if host.parse::<std::net::IpAddr>().is_ok() {
                    return Err(GuardrailError::invalid_argument(
                        "condition.domain",
                        "IP address given to domain_suffix; use ip_cidr condition instead",
                    ));
                }
                Ok(UserRuleCondition::DomainSuffix { domain: host })
            }
            "ip_cidr" | "cidr" | "ip" => {
                let raw = self
                    .cidr
                    .or(self.value)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let normalized = if raw.contains('/') {
                    raw
                } else if let Ok(ip) = raw.parse::<std::net::IpAddr>() {
                    match ip {
                        std::net::IpAddr::V4(_) => format!("{ip}/32"),
                        std::net::IpAddr::V6(_) => format!("{ip}/128"),
                    }
                } else {
                    raw
                };
                if IpCidr::parse(&normalized).is_none() {
                    return Err(GuardrailError::invalid_argument(
                        "condition.cidr",
                        &format!("invalid IP/CIDR '{normalized}'"),
                    ));
                }
                Ok(UserRuleCondition::IpCidr { cidr: normalized })
            }
            other => Err(GuardrailError::invalid_argument(
                "condition.type",
                &format!("unsupported condition type '{other}'"),
            )),
        }
    }
}

/// Validate a rule target (`auto:US`, `auto:JP`, `auto:fastest`, `direct`, `reject`, or node name).
pub fn validate_rule_outbound_target(raw: &str) -> Result<String, GuardrailError> {
    let parsed = PolicyTarget::parse(raw)
        .map_err(|msg| GuardrailError::invalid_argument("outbound", &msg))?;
    Ok(parsed.canonical_string())
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedRulesFile {
    version: u32,
    rules: Vec<UserRouteRule>,
}

/// Atomically persist user rules to an independent JSON file (`0600` on Unix) via unique temp+rename (P2-3).
pub fn save_user_rules_atomic(path: &Path, rules: &[UserRouteRule]) -> Result<(), ConfigError> {
    let body = serde_json::to_string_pretty(&PersistedRulesFile {
        version: 1,
        rules: rules.to_vec(),
    })?;
    write_atomic_restricted_file(path, body.as_bytes())
}

/// Load persisted user rules from `path`, returning an empty list if neither file nor `.bak` exists.
pub fn load_user_rules(path: &Path) -> Result<Vec<UserRouteRule>, ConfigError> {
    load_user_rules_with_recovery(path).map(|(rules, _)| rules)
}

/// Load persisted user rules with RSI #09 read-time control-char sanitization and automatic `.bak`
/// recovery if the primary `rules.json` is corrupted or truncated.
pub fn load_user_rules_with_recovery(
    path: &Path,
) -> Result<(Vec<UserRouteRule>, LoadRecoveryMeta), ConfigError> {
    let bak = backup_path_for(path);
    if !path.exists() {
        if bak.exists() {
            let (rules, sanitized_fields) = parse_and_sanitize_rules_file(&bak)?;
            return Ok((
                rules,
                LoadRecoveryMeta {
                    recovered_from_backup: true,
                    primary_error: Some("primary rules file missing".to_string()),
                    sanitized_fields,
                },
            ));
        }
        return Ok((Vec::new(), LoadRecoveryMeta::default()));
    }
    match parse_and_sanitize_rules_file(path) {
        Ok((rules, sanitized_fields)) => Ok((
            rules,
            LoadRecoveryMeta {
                recovered_from_backup: false,
                primary_error: None,
                sanitized_fields,
            },
        )),
        Err(primary_err) => {
            if bak.exists()
                && let Ok((rules, sanitized_fields)) = parse_and_sanitize_rules_file(&bak)
            {
                return Ok((
                    rules,
                    LoadRecoveryMeta {
                        recovered_from_backup: true,
                        primary_error: Some(primary_err.to_string()),
                        sanitized_fields,
                    },
                ));
            }
            Err(primary_err)
        }
    }
}

fn parse_and_sanitize_rules_file(path: &Path) -> Result<(Vec<UserRouteRule>, usize), ConfigError> {
    let raw = fs::read_to_string(path)?;
    let mut parsed: PersistedRulesFile = serde_json::from_str(&raw)?;
    let sanitized = sanitize_user_rules(&mut parsed.rules);
    Ok((parsed.rules, sanitized))
}

/// Strip control characters from loaded `UserRouteRule` fields (RSI #09 secondary read sanitization).
pub fn sanitize_user_rules(rules: &mut [UserRouteRule]) -> usize {
    let mut changes = 0usize;
    for rule in rules {
        let (clean_id, c1) = sanitize_control_text(&rule.id);
        if c1 {
            rule.id = clean_id;
            changes += 1;
        }
        let (clean_ob, c2) = sanitize_control_text(&rule.outbound);
        if c2 {
            rule.outbound = clean_ob;
            changes += 1;
        }
        if let Some(ref note) = rule.note {
            let (clean_note, cn) = sanitize_control_text(note);
            if clean_note.is_empty() {
                rule.note = None;
                changes += 1;
            } else if cn {
                rule.note = Some(clean_note);
                changes += 1;
            }
        }
        match &mut rule.condition {
            UserRuleCondition::ServicePack { id } => {
                let (c, ch) = sanitize_control_text(id);
                if ch {
                    *id = c;
                    changes += 1;
                }
            }
            UserRuleCondition::AppProcess { name_or_bundle, .. } => {
                let (c, ch) = sanitize_control_text(name_or_bundle);
                if ch {
                    *name_or_bundle = c;
                    changes += 1;
                }
            }
            UserRuleCondition::DomainSuffix { domain } => {
                let (c, ch) = sanitize_control_text(domain);
                if ch {
                    *domain = c;
                    changes += 1;
                }
            }
            UserRuleCondition::IpCidr { cidr } => {
                let (c, ch) = sanitize_control_text(cidr);
                if ch {
                    *cidr = c;
                    changes += 1;
                }
            }
        }
    }
    changes
}
