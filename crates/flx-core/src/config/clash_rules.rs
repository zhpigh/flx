//! Clash/Mihomo `rules:` & `rule-providers` payload parser mapping all Clash rule types
//! (`GEOIP`, `GEOSITE`, `IP-CIDR`/`IP-CIDR6`, `PROCESS-NAME`, `DOMAIN-KEYWORD`, `DST-PORT`,
//! `MATCH`, `no-resolve`) into executable `flx-core` `RouteRule`s.

use crate::config::clash_providers::{MAX_RULE_PROVIDER_RULES, RuleProviderBehavior};
use crate::config::surge::SurgeRule;
use crate::config::{ConfigError, sanitize_control_text};
use crate::routing::{RouteRule, RuleExpr};

/// Parse a single Clash rule line (e.g. `GEOIP,CN,DIRECT,no-resolve`, `DST-PORT,443,PROXY`,
/// `PROCESS-NAME,curl,DIRECT`, `MATCH,PROXY`) into a normalized `SurgeRule`.
pub fn parse_clash_rule_line(raw: &str) -> Option<SurgeRule> {
    let (clean, _) = sanitize_control_text(raw);
    let trimmed = clean.trim().trim_matches(['"', '\'']);
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
    if parts.len() < 2 {
        return None;
    }
    let rule_type = parts[0].to_ascii_uppercase();
    if matches!(rule_type.as_str(), "MATCH" | "FINAL") {
        let target = parts[1].to_string();
        if target.is_empty() {
            return None;
        }
        return Some(SurgeRule {
            rule_type,
            pattern: None,
            target,
            modifiers: parts[2..]
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase())
                .collect(),
        });
    }
    if parts.len() < 3 {
        return None;
    }
    let pattern = parts[1].to_string();
    let target = parts[2].to_string();
    if pattern.is_empty() || target.is_empty() {
        return None;
    }
    let modifiers = parts[3..]
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    Some(SurgeRule {
        rule_type,
        pattern: Some(pattern),
        target,
        modifiers,
    })
}

/// Map a parsed Clash/Surge rule into an executable `flx-core` `RouteRule`.
/// Supports `DOMAIN`, `DOMAIN-SUFFIX`, `DOMAIN-KEYWORD`, `IP-CIDR`, `IP-CIDR6`,
/// `GEOIP`, `GEOSITE`, `PROCESS-NAME`, `DST-PORT`, `MATCH`/`FINAL`.
pub fn clash_rule_to_route_rule(rule: &SurgeRule, id: String) -> Option<RouteRule> {
    let rt = rule.rule_type.to_ascii_uppercase();
    let expr = match rt.as_str() {
        "MATCH" | "FINAL" => RuleExpr::MatchAll,
        "DOMAIN" => RuleExpr::DomainExact(rule.pattern.clone()?),
        "DOMAIN-SUFFIX" => RuleExpr::DomainSuffix(rule.pattern.clone()?),
        "DOMAIN-KEYWORD" => RuleExpr::DomainKeyword(rule.pattern.clone()?),
        "IP-CIDR" | "IP-CIDR6" => RuleExpr::IpCidr(rule.pattern.clone()?),
        "GEOIP" => RuleExpr::GeoIp(rule.pattern.as_deref()?.trim().to_ascii_uppercase()),
        "GEOSITE" => RuleExpr::GeoSite(rule.pattern.as_deref()?.trim().to_ascii_uppercase()),
        "PROCESS-NAME" => RuleExpr::AppProcess {
            name_or_bundle: rule.pattern.clone()?,
            include_children: true,
        },
        "DST-PORT" => {
            let port: u16 = rule.pattern.as_deref()?.trim().parse().ok()?;
            if port == 0 {
                return None;
            }
            RuleExpr::DstPort(port)
        }
        _ => return None,
    };
    let outbound = normalize_clash_target(&rule.target);
    Some(RouteRule { id, expr, outbound })
}

fn normalize_clash_target(raw: &str) -> String {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("DIRECT") {
        "direct".to_string()
    } else if t.eq_ignore_ascii_case("REJECT") || t.eq_ignore_ascii_case("REJECT-DROP") {
        "reject".to_string()
    } else {
        t.to_string()
    }
}

/// Parse a fetched `rule-providers` payload (`domain`, `ipcidr`, or `classical`, YAML `payload:`
/// or plain line-delimited format) into bounded `RouteRule`s targeting `target_outbound`.
pub fn parse_rule_provider_payload(
    provider_name: &str,
    behavior: RuleProviderBehavior,
    raw: &str,
    target_outbound: &str,
) -> Result<Vec<RouteRule>, ConfigError> {
    let target = normalize_clash_target(target_outbound);
    let mut rules = Vec::new();
    for line in raw.lines() {
        let stripped = line.split('#').next().unwrap_or("").trim();
        if stripped.is_empty() || stripped == "payload:" {
            continue;
        }
        let item = stripped
            .strip_prefix('-')
            .map(str::trim)
            .unwrap_or(stripped)
            .trim_matches(['"', '\''])
            .trim();
        if item.is_empty() {
            continue;
        }
        if rules.len() >= MAX_RULE_PROVIDER_RULES {
            return Err(ConfigError::ParseError(format!(
                "rule-provider '{provider_name}' exceeds {MAX_RULE_PROVIDER_RULES}-rule cap"
            )));
        }
        let rule_id = format!("provider:{provider_name}:{}", rules.len());
        match behavior {
            RuleProviderBehavior::Domain => {
                if let Some(suf) = item.strip_prefix("+.").or_else(|| item.strip_prefix('.')) {
                    let clean = suf.to_ascii_lowercase();
                    if is_valid_rule_domain(&clean) {
                        rules.push(RouteRule {
                            id: rule_id,
                            expr: RuleExpr::DomainSuffix(clean),
                            outbound: target.clone(),
                        });
                    }
                } else {
                    let clean = item.to_ascii_lowercase();
                    if is_valid_rule_domain(&clean) {
                        rules.push(RouteRule {
                            id: rule_id,
                            expr: RuleExpr::DomainExact(clean),
                            outbound: target.clone(),
                        });
                    }
                }
            }
            RuleProviderBehavior::IpCidr => {
                if crate::routing::trie::IpCidr::parse(item).is_some() {
                    rules.push(RouteRule {
                        id: rule_id,
                        expr: RuleExpr::IpCidr(item.to_string()),
                        outbound: target.clone(),
                    });
                }
            }
            RuleProviderBehavior::Classical => {
                let synthetic = if item.split(',').count() == 2
                    && !item.to_ascii_uppercase().starts_with("MATCH")
                {
                    format!("{item},{target}")
                } else {
                    item.to_string()
                };
                if let Some(parsed) = parse_clash_rule_line(&synthetic)
                    && let Some(mut rr) = clash_rule_to_route_rule(&parsed, rule_id)
                {
                    rr.outbound = target.clone();
                    rules.push(rr);
                }
            }
        }
    }
    Ok(rules)
}

fn is_valid_rule_domain(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && !s.starts_with('.')
        && !s.ends_with('.')
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_')
}
