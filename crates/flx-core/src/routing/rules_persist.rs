//! RSI #09/#12 validated atomic persistence, `.bak` dual-generation recovery, and secondary
//! semantic/anti-self-lockout validation for `rules.json` (user rules + per-node policies).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{
    ConfigError, LoadRecoveryMeta, backup_path_for, is_permission_refusal, path_exists_nofollow,
    read_regular_file_nofollow, sanitize_control_text, write_atomic_restricted_file_checked,
};
use crate::routing::node_policy::{
    MAX_NODE_POLICIES, MAX_NODE_POLICY_CONDITIONS, MAX_USER_RULES, NodePolicy,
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

#[derive(Debug, Serialize, Deserialize)]
struct PersistedRulesFile {
    version: u32,
    #[serde(default)]
    rules: Vec<UserRouteRule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    node_policies: BTreeMap<String, NodePolicy>,
}

fn is_valid_rules_bytes(raw: &[u8]) -> bool {
    serde_json::from_slice::<PersistedRulesFile>(raw).is_ok()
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
    let clean_policies: BTreeMap<String, NodePolicy> = node_policies
        .iter()
        .filter(|(_, p)| !p.is_empty())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let body = serde_json::to_string_pretty(&PersistedRulesFile {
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
    let bak = backup_path_for(path);
    if !path_exists_nofollow(path) {
        if path_exists_nofollow(&bak) {
            let (doc, sanitized_fields) = parse_and_sanitize_rules_file(&bak)?;
            return Ok((
                doc,
                LoadRecoveryMeta {
                    recovered_from_backup: true,
                    primary_error: Some("primary rules file missing".to_string()),
                    sanitized_fields,
                },
            ));
        }
        return Ok((RulesDocument::default(), LoadRecoveryMeta::default()));
    }
    match parse_and_sanitize_rules_file(path) {
        Ok((doc, sanitized_fields)) => Ok((
            doc,
            LoadRecoveryMeta {
                recovered_from_backup: false,
                primary_error: None,
                sanitized_fields,
            },
        )),
        Err(primary_err) => {
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
                && let Ok((doc, sanitized_fields)) = parse_and_sanitize_rules_file(&bak)
            {
                return Ok((
                    doc,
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

fn parse_and_sanitize_rules_file(path: &Path) -> Result<(RulesDocument, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let mut parsed: PersistedRulesFile = serde_json::from_slice(&raw)?;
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
