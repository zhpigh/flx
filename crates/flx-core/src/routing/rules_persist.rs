//! RSI #09/#12 validated atomic persistence, `.bak` dual-generation recovery, and secondary
//! semantic/anti-self-lockout validation for `rules.json` (user rules + per-node policies).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::config::{
    ConfigError, LoadRecoveryMeta, read_regular_file_nofollow, sanitize_control_text,
    write_atomic_restricted_file_checked,
};
use crate::routing::node_policy::{
    MAX_NODE_POLICIES, MAX_NODE_POLICY_CONDITIONS, MAX_USER_RULES, NodePolicy, NodePolicyMode,
    validate_node_policy_name,
};
use crate::routing::rules_dto::{canonicalize_rule_condition, sanitize_condition_chars};
use crate::routing::rules_store::{
    UserRouteRule, UserRuleCondition, validate_rule_outbound_target,
};
use crate::safety::AntiSelfLockoutPins;

/// Full persisted document stored in `rules.json` (100% backward compatible with v1 rule-only files).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RulesDocument {
    pub rules: Vec<UserRouteRule>,
    pub node_policies: BTreeMap<String, NodePolicy>,
}

#[derive(Debug, Serialize)]
struct PersistedRulesFile {
    version: u32,
    rules: Vec<UserRouteRule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    node_policies: BTreeMap<String, NodePolicy>,
}

fn parse_cond_val(v: &Value) -> Result<UserRuleCondition, ConfigError> {
    let me = |e: crate::GuardrailError| ConfigError::ParseError(e.to_string());
    let o = crate::JsonObj::from_value(v, false).map_err(me)?;
    match o.req_str("type").map_err(me)?.as_str() {
        "service_pack" => Ok(UserRuleCondition::ServicePack {
            id: o.req_str("id").map_err(me)?,
        }),
        "app_process" => Ok(UserRuleCondition::AppProcess {
            name_or_bundle: o.req_str("name_or_bundle").map_err(me)?,
            include_children: o.opt_bool("include_children").map_err(me)?.unwrap_or(true),
        }),
        "domain_suffix" => Ok(UserRuleCondition::DomainSuffix {
            domain: o.req_str("domain").map_err(me)?,
        }),
        "ip_cidr" => Ok(UserRuleCondition::IpCidr {
            cidr: o.req_str("cidr").map_err(me)?,
        }),
        "api_endpoint" => Ok(UserRuleCondition::ApiEndpoint {
            host: o.req_str("host").map_err(me)?,
            port: o.opt_u16("port").map_err(me)?,
            path_prefix: o.opt_str("path_prefix").map_err(me)?,
        }),
        "process_and_target" => Ok(UserRuleCondition::ProcessAndTarget {
            process: o.req_str("process").map_err(me)?,
            target_host: o.req_str("target_host").map_err(me)?,
        }),
        other => Err(ConfigError::ParseError(format!(
            "unknown UserRuleCondition type `{other}`"
        ))),
    }
}

fn parse_cond_arr(
    o: &crate::JsonObj<'_>,
    key: &str,
) -> Result<Vec<UserRuleCondition>, ConfigError> {
    let mut out = Vec::new();
    match o.get(key) {
        None | Some(Value::Null) => {}
        Some(Value::Array(arr)) => {
            for item in arr {
                out.push(parse_cond_val(item)?);
            }
        }
        Some(_) => return Err(ConfigError::ParseError(format!("invalid {key} array"))),
    }
    Ok(out)
}

#[inline(never)]
pub(crate) fn parse_rules_and_policies_from_obj(
    o: &crate::JsonObj<'_>,
    rules_key: &str,
) -> Result<(Vec<UserRouteRule>, BTreeMap<String, NodePolicy>), ConfigError> {
    let me = |e: crate::GuardrailError| ConfigError::ParseError(e.to_string());
    let mut rules = Vec::new();
    match o.get(rules_key) {
        None | Some(Value::Null) => {}
        Some(Value::Array(arr)) => {
            for item in arr {
                let ro = crate::JsonObj::from_value(item, false).map_err(me)?;
                let cond_v = ro
                    .get("condition")
                    .ok_or_else(|| ConfigError::ParseError("missing condition".into()))?;
                rules.push(UserRouteRule {
                    id: ro.req_str("id").map_err(me)?,
                    enabled: ro.opt_bool("enabled").map_err(me)?.unwrap_or(true),
                    condition: parse_cond_val(cond_v)?,
                    outbound: ro.req_str("outbound").map_err(me)?,
                    note: ro.opt_str("note").map_err(me)?,
                });
            }
        }
        Some(_) => return Err(ConfigError::ParseError("invalid rules array".into())),
    }
    let mut node_policies = BTreeMap::new();
    match o.get("node_policies") {
        None | Some(Value::Null) => {}
        Some(Value::Object(m)) => {
            for (k, v) in m {
                let po = crate::JsonObj::from_value(v, false).map_err(me)?;
                let mode_override = match po.opt_str("mode_override").map_err(me)?.as_deref() {
                    None | Some("follow_global") => NodePolicyMode::FollowGlobal,
                    Some("force_global") => NodePolicyMode::ForceGlobal,
                    Some("rule_only") => NodePolicyMode::RuleOnly,
                    Some(other) => {
                        return Err(ConfigError::ParseError(format!(
                            "invalid mode_override `{other}`"
                        )));
                    }
                };
                node_policies.insert(
                    k.clone(),
                    NodePolicy {
                        mode_override,
                        allow_only: parse_cond_arr(&po, "allow_only")?,
                        direct_bypass: parse_cond_arr(&po, "direct_bypass")?,
                    },
                );
            }
        }
        Some(_) => return Err(ConfigError::ParseError("invalid node_policies map".into())),
    }
    Ok((rules, node_policies))
}

#[inline(never)]
fn parse_rules_file_bytes(raw: &[u8]) -> Result<PersistedRulesFile, ConfigError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    let me = |e: crate::GuardrailError| ConfigError::ParseError(e.to_string());
    let o = crate::JsonObj::from_value(&val, false).map_err(me)?;
    let version = o.req_u32("version").map_err(me)?;
    let (rules, node_policies) = parse_rules_and_policies_from_obj(&o, "rules")?;
    Ok(PersistedRulesFile {
        version,
        rules,
        node_policies,
    })
}

fn is_valid_rules_bytes(raw: &[u8]) -> bool {
    parse_rules_file_bytes(raw).is_ok()
}

/// Atomically persist user rules (`0600` on Unix) via CSPRNG temp+sync+rename and validated `.bak`.
pub fn save_user_rules_atomic(path: &Path, rules: &[UserRouteRule]) -> Result<(), ConfigError> {
    save_rules_document_atomic(path, rules, &BTreeMap::new())
}

/// Atomically persist both user rules and per-node policies (`0600`, `O_NOFOLLOW`, validated `.bak`).
pub fn save_rules_document_atomic(
    path: &Path,
    rules: &[UserRouteRule],
    node_policies: &BTreeMap<String, NodePolicy>,
) -> Result<(), ConfigError> {
    let mut clean_policies = BTreeMap::new();
    for (k, v) in node_policies {
        if !v.is_empty() {
            clean_policies.insert(k.clone(), v.clone());
        }
    }
    let body = crate::to_pretty_json_string(&PersistedRulesFile {
        version: 1,
        rules: rules.to_vec(),
        node_policies: clean_policies,
    })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_rules_bytes)
}

/// Load persisted user rules from `path`, returning an empty list if neither file nor `.bak` exists.
pub fn load_user_rules(path: &Path) -> Result<Vec<UserRouteRule>, ConfigError> {
    load_user_rules_with_recovery(path).map(|(rules, _)| rules)
}

/// Load persisted user rules with RSI #09 secondary semantic/anti-self-lockout validation and `.bak` recovery.
pub fn load_user_rules_with_recovery(
    path: &Path,
) -> Result<(Vec<UserRouteRule>, LoadRecoveryMeta), ConfigError> {
    load_rules_document_with_recovery(path).map(|(doc, meta)| (doc.rules, meta))
}

/// Load both user rules and per-node policies with RSI #09/#12 `.bak` recovery and OOM-safe reads.
pub fn load_rules_document_with_recovery(
    path: &Path,
) -> Result<(RulesDocument, LoadRecoveryMeta), ConfigError> {
    crate::config::persistence::load_file_with_bak_recovery(
        path,
        "primary rules file missing",
        RulesDocument::default,
        parse_and_sanitize_rules_file,
    )
}

fn parse_and_sanitize_rules_file(path: &Path) -> Result<(RulesDocument, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let mut parsed = parse_rules_file_bytes(&raw)?;
    let mut sanitized = sanitize_and_filter_user_rules(&mut parsed.rules);
    sanitized += sanitize_and_filter_node_policies(&mut parsed.node_policies);
    Ok((
        RulesDocument {
            rules: parsed.rules,
            node_policies: parsed.node_policies,
        },
        sanitized,
    ))
}

/// Strip control characters and canonicalize loaded `UserRouteRule` fields (in-place helper).
pub fn sanitize_user_rules(rules: &mut [UserRouteRule]) -> usize {
    let mut changes = 0usize;
    for rule in rules {
        changes += sanitize_single_rule_chars(rule);
    }
    changes
}

/// Full RSI #09 read-time sanitization & validation: strips control chars, canonicalizes valid
/// domains/endpoints/CIDRs/outbounds, and drops rules with illegal hosts, unknown service packs,
/// invalid outbounds, or Anti-Self-Lockout conflicts.
pub fn sanitize_and_filter_user_rules(rules: &mut Vec<UserRouteRule>) -> usize {
    let pins = AntiSelfLockoutPins::default();
    let mut changes = 0usize;
    let mut kept = Vec::with_capacity(rules.len().min(MAX_USER_RULES));
    for mut rule in rules.drain(..) {
        if kept.len() >= MAX_USER_RULES {
            changes += 1;
            continue;
        }
        changes += sanitize_single_rule_chars(&mut rule);
        if rule.id.is_empty() || rule.id.len() > 128 {
            changes += 1;
            continue;
        }
        let Ok(canon_ob) = validate_rule_outbound_target(&rule.outbound) else {
            changes += 1;
            continue;
        };
        if canon_ob != rule.outbound {
            rule.outbound = canon_ob;
            changes += 1;
        }
        match canonicalize_rule_condition(&mut rule.condition) {
            Some(c) => changes += c,
            None => {
                changes += 1;
                continue;
            }
        }
        let expr = rule.condition.to_rule_expr();
        if pins.conflicts_with_loopback(&expr).is_some()
            || (rule.outbound.eq_ignore_ascii_case("reject")
                && pins.conflicts_with_expr(&expr).is_some())
        {
            changes += 1;
            continue;
        }
        kept.push(rule);
    }
    *rules = kept;
    changes
}

/// Full RSI #09 read-time sanitization & validation for persisted per-node policies.
pub fn sanitize_and_filter_node_policies(policies: &mut BTreeMap<String, NodePolicy>) -> usize {
    let pins = AntiSelfLockoutPins::default();
    let mut changes = 0usize;
    let mut kept = BTreeMap::new();
    for (raw_name, mut policy) in std::mem::take(policies) {
        if kept.len() >= MAX_NODE_POLICIES {
            changes += 1;
            continue;
        }
        let (clean_name, name_changed) = sanitize_control_text(&raw_name);
        if name_changed {
            changes += 1;
        }
        let Ok(valid_name) = validate_node_policy_name(&clean_name) else {
            changes += 1;
            continue;
        };
        changes += sanitize_condition_vec(&mut policy.allow_only, &pins);
        changes += sanitize_condition_vec(&mut policy.direct_bypass, &pins);
        if policy.is_empty() {
            changes += 1;
            continue;
        }
        kept.insert(valid_name, policy);
    }
    *policies = kept;
    changes
}

fn sanitize_condition_vec(
    conditions: &mut Vec<UserRuleCondition>,
    pins: &AntiSelfLockoutPins,
) -> usize {
    let mut changes = 0usize;
    let mut kept = Vec::with_capacity(conditions.len().min(MAX_NODE_POLICY_CONDITIONS));
    for mut cond in conditions.drain(..) {
        if kept.len() >= MAX_NODE_POLICY_CONDITIONS {
            changes += 1;
            continue;
        }
        changes += sanitize_condition_chars(&mut cond);
        match canonicalize_rule_condition(&mut cond) {
            Some(c) => changes += c,
            None => {
                changes += 1;
                continue;
            }
        }
        if pins.conflicts_with_loopback(&cond.to_rule_expr()).is_some() {
            changes += 1;
            continue;
        }
        kept.push(cond);
    }
    *conditions = kept;
    changes
}

fn sanitize_single_rule_chars(rule: &mut UserRouteRule) -> usize {
    let mut changes = 0usize;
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
    changes + sanitize_condition_chars(&mut rule.condition)
}
