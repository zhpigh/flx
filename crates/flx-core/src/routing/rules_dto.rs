//! Untrusted JSON ingress DTO for `rules.set` & `NodePolicy` condition validation (L-017 zero-trust boundary).

use serde::Deserialize;

use crate::config::sanitize_control_text;
use crate::host::extract_canonical_host;
use crate::routing::endpoint::{
    validate_api_endpoint, validate_process_name, validate_target_host,
};
use crate::routing::rules_store::UserRuleCondition;
use crate::routing::service_packs::lookup_service_pack;
use crate::routing::trie::IpCidr;
use crate::safety::GuardrailError;

/// Untrusted JSON ingress DTO for `rules.set` & `NodePolicy` condition validation (L-017 zero-trust boundary).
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
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub path_prefix: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub process: Option<String>,
    #[serde(default)]
    pub target_host: Option<String>,
}

fn pick_single_alias(
    field: &str,
    candidates: [Option<String>; 3],
) -> Result<Option<String>, GuardrailError> {
    let mut chosen = None;
    for item in candidates.into_iter().flatten() {
        if chosen.is_some() {
            return Err(GuardrailError::invalid_argument(
                field,
                "conflicting alias keys supplied simultaneously",
            ));
        }
        chosen = Some(item);
    }
    Ok(chosen)
}

impl UntrustedConditionDto {
    /// Parse directly from `&serde_json::Value` without monomorphizing `serde_json::from_value`.
    #[inline(never)]
    pub fn from_json_value(v: &serde_json::Value) -> Result<Self, GuardrailError> {
        let obj = crate::JsonObj::from_value(v, false)?;
        Ok(Self {
            kind: obj.req_str("type")?,
            id: obj.opt_str("id")?,
            value: obj.opt_str("value")?,
            domain: obj.opt_str("domain")?,
            cidr: obj.opt_str("cidr")?,
            name_or_bundle: obj.opt_str("name_or_bundle")?,
            include_children: obj.opt_bool("include_children")?,
            host: obj.opt_str("host")?,
            port: obj.opt_u16("port")?,
            path_prefix: obj.opt_str("path_prefix")?,
            path: obj.opt_str("path")?,
            process: obj.opt_str("process")?,
            target_host: obj.opt_str("target_host")?,
        })
    }

    /// Validate and canonicalize untrusted input into a safe `UserRuleCondition`.
    /// Automatically strips full URL schemes/paths/queries for `domain_suffix` inputs, strictly
    /// rejects conflicting alias dual-keys (RSI #19), and validates `api_endpoint` and
    /// `process_and_target` against control chars/backslashes/ReDoS.
    pub fn into_validated(self) -> Result<UserRuleCondition, GuardrailError> {
        let kind = self.kind.trim().to_ascii_lowercase().replace('-', "_");
        match kind.as_str() {
            "service_pack" | "service" => {
                let raw = pick_single_alias("condition.id", [self.id, self.value, None])?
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
                let raw = pick_single_alias(
                    "condition.name_or_bundle",
                    [self.name_or_bundle, self.value, None],
                )?
                .unwrap_or_default();
                let clean = validate_process_name(&raw).map_err(|_| {
                    GuardrailError::invalid_argument(
                        "condition.name_or_bundle",
                        "app/process name must be a non-empty printable string",
                    )
                })?;
                Ok(UserRuleCondition::AppProcess {
                    name_or_bundle: clean,
                    include_children: self.include_children.unwrap_or(true),
                })
            }
            "domain_suffix" | "domain" => {
                let raw = pick_single_alias("condition.domain", [self.domain, self.value, None])?
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if raw.is_empty() {
                    return Err(GuardrailError::invalid_argument(
                        "condition.domain",
                        "domain cannot be empty",
                    ));
                }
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
                let raw = pick_single_alias("condition.cidr", [self.cidr, self.value, None])?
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
            "api_endpoint" | "api" | "endpoint" => {
                let raw_host =
                    pick_single_alias("condition.host", [self.host, self.domain, self.value])?
                        .unwrap_or_default();
                let raw_path = pick_single_alias(
                    "condition.path_prefix",
                    [self.path_prefix, self.path, None],
                )?;
                let (host, port, path_prefix) =
                    validate_api_endpoint(&raw_host, self.port, raw_path.as_deref())?;
                Ok(UserRuleCondition::ApiEndpoint {
                    host,
                    port,
                    path_prefix,
                })
            }
            "process_and_target" | "process_target" | "app_target" => {
                let raw_proc = pick_single_alias(
                    "condition.process",
                    [self.process, self.name_or_bundle, None],
                )?
                .unwrap_or_default();
                let raw_target = pick_single_alias(
                    "condition.target_host",
                    [self.target_host, self.host, self.domain],
                )?
                .unwrap_or_default();
                let process = validate_process_name(&raw_proc)?;
                let target_host = validate_target_host(&raw_target)?;
                Ok(UserRuleCondition::ProcessAndTarget {
                    process,
                    target_host,
                })
            }
            other => Err(GuardrailError::invalid_argument(
                "condition.type",
                &format!("unsupported condition type '{other}'"),
            )),
        }
    }
}

pub(crate) fn sanitize_condition_chars(cond: &mut UserRuleCondition) -> usize {
    let mut changes = 0usize;
    let mut clean_str = |s: &mut String| {
        let (c, ch) = sanitize_control_text(s);
        if ch {
            *s = c;
            changes += 1;
        }
    };
    match cond {
        UserRuleCondition::ServicePack { id } => clean_str(id),
        UserRuleCondition::AppProcess { name_or_bundle, .. } => clean_str(name_or_bundle),
        UserRuleCondition::DomainSuffix { domain } => clean_str(domain),
        UserRuleCondition::IpCidr { cidr } => clean_str(cidr),
        UserRuleCondition::ApiEndpoint {
            host, path_prefix, ..
        } => {
            clean_str(host);
            if let Some(ref mut pfx) = *path_prefix {
                clean_str(pfx);
            }
        }
        UserRuleCondition::ProcessAndTarget {
            process,
            target_host,
        } => {
            clean_str(process);
            clean_str(target_host);
        }
    }
    changes
}

pub(crate) fn canonicalize_rule_condition(cond: &mut UserRuleCondition) -> Option<usize> {
    match cond {
        UserRuleCondition::ServicePack { id } => {
            let pack = lookup_service_pack(&id.to_ascii_lowercase())?;
            let changed = usize::from(id.as_str() != pack.id);
            if changed > 0 {
                *id = pack.id.to_string();
            }
            Some(changed)
        }
        UserRuleCondition::AppProcess { name_or_bundle, .. } => {
            validate_process_name(name_or_bundle).ok()?;
            Some(0)
        }
        UserRuleCondition::DomainSuffix { domain } => {
            let stripped = domain
                .trim_start_matches("*.")
                .trim_start_matches('.')
                .to_string();
            let host = extract_canonical_host(&stripped).ok()?;
            if host.parse::<std::net::IpAddr>().is_ok() {
                return None;
            }
            let changed = usize::from(host != *domain);
            if changed > 0 {
                *domain = host;
            }
            Some(changed)
        }
        UserRuleCondition::IpCidr { cidr } => {
            let normalized = if cidr.contains('/') {
                cidr.clone()
            } else if let Ok(ip) = cidr.parse::<std::net::IpAddr>() {
                match ip {
                    std::net::IpAddr::V4(_) => format!("{ip}/32"),
                    std::net::IpAddr::V6(_) => format!("{ip}/128"),
                }
            } else {
                return None;
            };
            IpCidr::parse(&normalized)?;
            let changed = usize::from(normalized != *cidr);
            if changed > 0 {
                *cidr = normalized;
            }
            Some(changed)
        }
        UserRuleCondition::ApiEndpoint {
            host,
            port,
            path_prefix,
        } => {
            let (canon_host, canon_port, canon_path) =
                validate_api_endpoint(host, *port, path_prefix.as_deref()).ok()?;
            let mut changed = 0usize;
            if canon_host != *host {
                *host = canon_host;
                changed += 1;
            }
            if canon_port != *port {
                *port = canon_port;
                changed += 1;
            }
            if canon_path != *path_prefix {
                *path_prefix = canon_path;
                changed += 1;
            }
            Some(changed)
        }
        UserRuleCondition::ProcessAndTarget {
            process,
            target_host,
        } => {
            let canon_proc = validate_process_name(process).ok()?;
            let canon_host = validate_target_host(target_host).ok()?;
            let mut changed = 0usize;
            if canon_proc != *process {
                *process = canon_proc;
                changed += 1;
            }
            if canon_host != *target_host {
                *target_host = canon_host;
                changed += 1;
            }
            Some(changed)
        }
    }
}
