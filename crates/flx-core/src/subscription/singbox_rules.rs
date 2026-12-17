//! Sing-box JSON `route.rules` & `route.final` parser mapped into `SurgeRule`.

use serde_json::{Map, Value};

use crate::config::ConfigError;
use crate::config::surge::SurgeRule;
use crate::subscription::guard::{MAX_SUBSCRIPTION_RULES, has_control_char};

/// Parse `route.rules` and `route.final` from a Sing-box JSON root object.
#[inline(never)]
pub(crate) fn parse_singbox_route_rules(root: &Value) -> Result<Vec<SurgeRule>, ConfigError> {
    let Some(route) = root.get("route").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    if let Some(arr) = route.get("rules").and_then(Value::as_array) {
        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(outbound) = obj
                .get("outbound")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && !has_control_char(s))
            else {
                continue;
            };
            append_rule_values(obj, "domain", "DOMAIN", outbound, &mut out)?;
            append_rule_values(obj, "domain_suffix", "DOMAIN-SUFFIX", outbound, &mut out)?;
            append_rule_values(obj, "domain_keyword", "DOMAIN-KEYWORD", outbound, &mut out)?;
            append_rule_values(obj, "geosite", "GEOSITE", outbound, &mut out)?;
            append_rule_values(obj, "geoip", "GEOIP", outbound, &mut out)?;
            append_rule_values(obj, "process_name", "PROCESS-NAME", outbound, &mut out)?;
            append_cidr_values(obj, "ip_cidr", outbound, &mut out)?;
            append_port_values(obj, "port", outbound, &mut out)?;
        }
    }
    if let Some(final_target) = route
        .get("final")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !has_control_char(s))
        && out.len() < MAX_SUBSCRIPTION_RULES
    {
        out.push(SurgeRule {
            rule_type: "FINAL".to_string(),
            pattern: None,
            target: final_target.to_string(),
            modifiers: Vec::new(),
        });
    }
    Ok(out)
}

fn collect_str_values(val: &Value) -> Vec<String> {
    match val {
        Value::String(s) => vec![s.clone()],
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

fn push_rule(
    out: &mut Vec<SurgeRule>,
    rule_type: &str,
    pattern: String,
    outbound: &str,
) -> Result<(), ConfigError> {
    if out.len() >= MAX_SUBSCRIPTION_RULES {
        return Err(ConfigError::ParseError(format!(
            "sing-box route.rules exceeds {MAX_SUBSCRIPTION_RULES} rule cap"
        )));
    }
    out.push(SurgeRule {
        rule_type: rule_type.to_string(),
        pattern: Some(pattern),
        target: outbound.to_string(),
        modifiers: Vec::new(),
    });
    Ok(())
}

fn append_rule_values(
    obj: &Map<String, Value>,
    key: &str,
    rule_type: &str,
    outbound: &str,
    out: &mut Vec<SurgeRule>,
) -> Result<(), ConfigError> {
    let Some(val) = obj.get(key) else {
        return Ok(());
    };
    for raw in collect_str_values(val) {
        let pat = raw.trim();
        if !pat.is_empty() && !has_control_char(pat) {
            push_rule(out, rule_type, pat.to_string(), outbound)?;
        }
    }
    Ok(())
}

fn append_cidr_values(
    obj: &Map<String, Value>,
    key: &str,
    outbound: &str,
    out: &mut Vec<SurgeRule>,
) -> Result<(), ConfigError> {
    let Some(val) = obj.get(key) else {
        return Ok(());
    };
    for raw in collect_str_values(val) {
        let pat = raw.trim();
        if !pat.is_empty() && !has_control_char(pat) {
            let rt = if pat.contains(':') {
                "IP-CIDR6"
            } else {
                "IP-CIDR"
            };
            push_rule(out, rt, pat.to_string(), outbound)?;
        }
    }
    Ok(())
}

fn append_port_values(
    obj: &Map<String, Value>,
    key: &str,
    outbound: &str,
    out: &mut Vec<SurgeRule>,
) -> Result<(), ConfigError> {
    let Some(val) = obj.get(key) else {
        return Ok(());
    };
    let ports: Vec<u16> = match val {
        Value::Number(n) => n
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
            .into_iter()
            .collect(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_u64)
            .filter_map(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
            .collect(),
        _ => Vec::new(),
    };
    for p in ports {
        push_rule(out, "DST-PORT", p.to_string(), outbound)?;
    }
    Ok(())
}
