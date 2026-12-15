//! Independent user fine-grained rules model, untrusted DTO validation (L-017), and atomic persistence.
//!
//! User rules and per-node policies are stored independently from subscription nodes (`rules.json`)
//! so refetching or replacing a subscription NEVER wipes out user routing rules.

use serde::{Deserialize, Serialize};

use crate::routing::endpoint::format_api_endpoint_summary;
use crate::routing::region::PolicyTarget;
pub use crate::routing::rules_dto::UntrustedConditionDto;
pub use crate::routing::rules_persist::{
    RulesDocument, load_rules_document_with_recovery, load_user_rules,
    load_user_rules_with_recovery, sanitize_and_filter_node_policies,
    sanitize_and_filter_user_rules, sanitize_user_rules, save_rules_document_atomic,
    save_user_rules_atomic,
};
use crate::routing::{RouteRule, RuleExpr};
use crate::safety::GuardrailError;

/// Fine-grained rule matching condition (6 zero-regex O(n) matcher classes).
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
    ApiEndpoint {
        host: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path_prefix: Option<String>,
    },
    ProcessAndTarget {
        process: String,
        target_host: String,
    },
}

/// Alias matching the Wave 16A four-layer rule specification (`RuleCondition`).
pub type RuleCondition = UserRuleCondition;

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
            Self::ApiEndpoint {
                host,
                port,
                path_prefix,
            } => RuleExpr::ApiEndpoint {
                host: host.clone(),
                port: *port,
                path_prefix: path_prefix.clone(),
            },
            Self::ProcessAndTarget {
                process,
                target_host,
            } => RuleExpr::ProcessAndTarget {
                process: process.clone(),
                target_host: target_host.clone(),
            },
        }
    }

    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::ServicePack { .. } => "service_pack",
            Self::AppProcess { .. } => "app_process",
            Self::DomainSuffix { .. } => "domain_suffix",
            Self::IpCidr { .. } => "ip_cidr",
            Self::ApiEndpoint { .. } => "api_endpoint",
            Self::ProcessAndTarget { .. } => "process_and_target",
        }
    }

    pub fn value_summary(&self) -> String {
        match self {
            Self::ServicePack { id } => id.clone(),
            Self::AppProcess { name_or_bundle, .. } => name_or_bundle.clone(),
            Self::DomainSuffix { domain } => domain.clone(),
            Self::IpCidr { cidr } => cidr.clone(),
            Self::ApiEndpoint {
                host,
                port,
                path_prefix,
            } => format_api_endpoint_summary(host, *port, path_prefix.as_deref()),
            Self::ProcessAndTarget {
                process,
                target_host,
            } => format!("{process} -> {target_host}"),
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

    /// Build an RSI #06 Serialize-only wire view of this condition.
    pub fn to_view(&self) -> UserRuleConditionView {
        match self {
            Self::ApiEndpoint {
                host,
                port,
                path_prefix,
            } => UserRuleConditionView {
                condition_type: self.kind_str().to_string(),
                value: self.value_summary(),
                host: Some(host.clone()),
                port: *port,
                path_prefix: path_prefix.clone(),
                process: None,
                target_host: None,
                include_children: None,
            },
            Self::ProcessAndTarget {
                process,
                target_host,
            } => UserRuleConditionView {
                condition_type: self.kind_str().to_string(),
                value: self.value_summary(),
                host: None,
                port: None,
                path_prefix: None,
                process: Some(process.clone()),
                target_host: Some(target_host.clone()),
                include_children: None,
            },
            _ => UserRuleConditionView {
                condition_type: self.kind_str().to_string(),
                value: self.value_summary(),
                host: None,
                port: None,
                path_prefix: None,
                process: None,
                target_host: None,
                include_children: self.include_children(),
            },
        }
    }
}

/// Read-only wire view of a rule condition (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UserRuleConditionView {
    #[serde(rename = "type")]
    pub condition_type: String,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_children: Option<bool>,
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
        let cv = self.condition.to_view();
        UserRuleView {
            id: self.id.clone(),
            enabled: self.enabled,
            condition_type: cv.condition_type,
            condition_value: cv.value,
            include_children: cv.include_children,
            host: cv.host,
            port: cv.port,
            path_prefix: cv.path_prefix,
            process: cv.process,
            target_host: cv.target_host,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_host: Option<String>,
    pub outbound: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Validate a rule target (`auto:US`, `auto:JP`, `auto:fastest`, `direct`, `reject`, or node name).
pub fn validate_rule_outbound_target(raw: &str) -> Result<String, GuardrailError> {
    let parsed = PolicyTarget::parse(raw)
        .map_err(|msg| GuardrailError::invalid_argument("outbound", &msg))?;
    Ok(parsed.canonical_string())
}
