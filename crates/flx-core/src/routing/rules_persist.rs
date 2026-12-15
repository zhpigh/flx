//! RSI #09 validated atomic persistence, `.bak` dual-generation recovery, and secondary
//! semantic/anti-self-lockout validation for `rules.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{
    ConfigError, LoadRecoveryMeta, backup_path_for, is_permission_refusal, path_exists_nofollow,
    read_regular_file_nofollow, sanitize_control_text, write_atomic_restricted_file_checked,
};
use crate::host::extract_canonical_host;
use crate::routing::rules_store::{
    UserRouteRule, UserRuleCondition, validate_rule_outbound_target,
};
use crate::routing::service_packs::lookup_service_pack;
use crate::routing::trie::IpCidr;
use crate::safety::AntiSelfLockoutPins;

#[derive(Debug, Serialize, Deserialize)]
struct PersistedRulesFile {
    version: u32,
    rules: Vec<UserRouteRule>,
}

fn is_valid_rules_bytes(raw: &[u8]) -> bool {
    serde_json::from_slice::<PersistedRulesFile>(raw).is_ok()
}

/// Atomically persist user rules (`0600` on Unix) via CSPRNG temp+sync+rename and validated `.bak`.
pub fn save_user_rules_atomic(path: &Path, rules: &[UserRouteRule]) -> Result<(), ConfigError> {
    let body = serde_json::to_string_pretty(&PersistedRulesFile {
        version: 1,
        rules: rules.to_vec(),
    })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_rules_bytes)
}

/// Load persisted user rules from `path`, returning an empty list if neither file nor `.bak` exists.
pub fn load_user_rules(path: &Path) -> Result<Vec<UserRouteRule>, ConfigError> {
    load_user_rules_with_recovery(path).map(|(rules, _)| rules)
}

/// Load persisted user rules with RSI #09 secondary semantic/anti-self-lockout validation and
/// automatic `.bak` recovery if the primary `rules.json` is corrupted or truncated.
pub fn load_user_rules_with_recovery(
    path: &Path,
) -> Result<(Vec<UserRouteRule>, LoadRecoveryMeta), ConfigError> {
    let bak = backup_path_for(path);
    if !path_exists_nofollow(path) {
        if path_exists_nofollow(&bak) {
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
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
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
    let raw = read_regular_file_nofollow(path)?;
    let text = String::from_utf8(raw)
        .map_err(|e| ConfigError::ParseError(format!("invalid UTF-8 in rules.json: {e}")))?;
    let mut parsed: PersistedRulesFile = serde_json::from_str(&text)?;
    let sanitized = sanitize_and_filter_user_rules(&mut parsed.rules);
    Ok((parsed.rules, sanitized))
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
/// domains/CIDRs/outbounds, and drops rules with illegal hosts, unknown service packs, invalid
/// outbounds, or Anti-Self-Lockout conflicts (loopback or `reject` on pinned LLM endpoints).
pub fn sanitize_and_filter_user_rules(rules: &mut Vec<UserRouteRule>) -> usize {
    let pins = AntiSelfLockoutPins::default();
    let mut changes = 0usize;
    let mut kept = Vec::with_capacity(rules.len());
    for mut rule in rules.drain(..) {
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
    changes
}

fn canonicalize_rule_condition(cond: &mut UserRuleCondition) -> Option<usize> {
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
            if name_or_bundle.is_empty() || name_or_bundle.len() > 256 {
                return None;
            }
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
    }
}
