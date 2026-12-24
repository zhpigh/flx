//! Wave 87A zero-regex deterministic AI/Human natural-language & structured rule draft
//! validator and preview generator (`rules.draft`).
//!
//! Strictly read-only: NEVER mutates persistent rules, strips URL credentials/queries/fragments,
//! validates conditions & outbounds via L-017 zero-trust rules, and flags Anti-Self-Lockout conflicts.

use std::net::IpAddr;

use serde::Serialize;
use serde_json::Value;

use crate::cjson as json;
use crate::future::contains_forbidden_host_char;
use crate::routing::RouteQuery;
use crate::routing::endpoint::{parse_target_endpoint, validate_process_name};
use crate::routing::rules_dto::UntrustedConditionDto;
use crate::routing::rules_store::{
    UserRuleCondition, UserRuleConditionView, validate_rule_outbound_target,
};
use crate::routing::service_packs::lookup_service_pack;
use crate::routing::trie::IpCidr;
use crate::safety::{AntiSelfLockoutPins, GuardrailError};

/// Hard maximum UTF-8 byte length for a natural-language rule prompt.
pub const MAX_RULE_DRAFT_PROMPT_BYTES: usize = 512;

/// Input request for `build_rule_draft_preview` (natural-language `prompt` or structured `condition`).
#[derive(Debug, Clone)]
pub struct RuleDraftInput {
    pub prompt: Option<String>,
    pub condition: Option<UntrustedConditionDto>,
    pub outbound: Option<String>,
    pub note: Option<String>,
    pub include_child_processes: Option<bool>,
    pub executable_name: Option<String>,
}

/// Read-only validated rule draft preview (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleDraftPreview {
    pub valid: bool,
    pub input_mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sanitized_prompt: Option<String>,
    pub condition: UserRuleCondition,
    pub condition_view: UserRuleConditionView,
    pub outbound: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_child_processes: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub executable_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub anti_self_lockout_conflict: bool,
    pub warnings: Vec<String>,
    pub apply_params: Value,
}

/// Validate and build a zero-regex rule draft preview from natural language or a structured DTO.
#[inline(never)]
pub fn build_rule_draft_preview(input: RuleDraftInput) -> Result<RuleDraftPreview, GuardrailError> {
    if let Some(cond_dto) = input.condition {
        let condition = cond_dto.into_validated()?;
        let raw_out = input
            .outbound
            .as_deref()
            .ok_or_else(|| GuardrailError::invalid_argument("outbound", "missing outbound"))?;
        let outbound = validate_rule_outbound_target(raw_out)?;
        return Ok(finalize_preview(
            "structured",
            None,
            condition,
            outbound,
            input.executable_name,
            input.note,
        ));
    }
    let raw = input
        .prompt
        .as_deref()
        .ok_or_else(|| GuardrailError::invalid_argument("prompt", "missing prompt or condition"))?;
    if raw.len() > MAX_RULE_DRAFT_PROMPT_BYTES || raw.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "prompt",
            "invalid or oversized prompt",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(GuardrailError::invalid_argument("prompt", "empty prompt"));
    }
    let (condition, raw_out, clean_prompt, parsed_exe) = parse_nl_prompt(
        trimmed,
        input.outbound.as_deref(),
        input.include_child_processes.unwrap_or(true),
        input.executable_name.as_deref(),
    )?;
    let outbound = validate_rule_outbound_target(&raw_out)?;
    let exe = input.executable_name.or(parsed_exe);
    let note = input.note.or_else(|| Some(clean_prompt.clone()));
    Ok(finalize_preview(
        "natural_language",
        Some(clean_prompt),
        condition,
        outbound,
        exe,
        note,
    ))
}

fn finalize_preview(
    input_mode: &'static str,
    sanitized_prompt: Option<String>,
    condition: UserRuleCondition,
    outbound: String,
    executable_name: Option<String>,
    note: Option<String>,
) -> RuleDraftPreview {
    let anti_self_lockout_conflict = check_anti_self_lockout_conflict(&condition, &outbound);
    let warnings = if anti_self_lockout_conflict {
        vec!["anti_self_lockout_pin_conflict".to_string()]
    } else {
        Vec::new()
    };
    let (eff_inc, eff_exe) = match &condition {
        UserRuleCondition::AppProcess {
            include_children, ..
        } => (Some(*include_children), executable_name),
        _ => (None, None),
    };
    let mut cond_json = crate::jval(&condition);
    if let (Some(obj), Some(inc)) = (cond_json.as_object_mut(), eff_inc) {
        obj.insert("include_child_processes".to_string(), json!(inc));
        if let Some(ref exe) = eff_exe {
            obj.insert("executable_name".to_string(), json!(exe));
        }
    }
    let mut apply = json!({
        "action": "upsert",
        "condition": cond_json,
        "outbound": outbound,
        "enabled": true,
    });
    if let Some(ref n) = note {
        apply["note"] = json!(n);
    }
    let condition_view = condition.to_view();
    RuleDraftPreview {
        valid: !anti_self_lockout_conflict,
        input_mode,
        sanitized_prompt,
        condition,
        condition_view,
        outbound,
        include_child_processes: eff_inc,
        executable_name: eff_exe,
        note,
        anti_self_lockout_conflict,
        warnings,
        apply_params: apply,
    }
}

fn check_anti_self_lockout_conflict(cond: &UserRuleCondition, outbound: &str) -> bool {
    if !outbound.eq_ignore_ascii_case("reject") && !outbound.eq_ignore_ascii_case("block") {
        return false;
    }
    let pins = AntiSelfLockoutPins::default();
    match cond {
        UserRuleCondition::DomainSuffix { domain } => {
            pins.is_pinned_query(&RouteQuery::new(Some(domain.clone()), None))
        }
        UserRuleCondition::ApiEndpoint { host, .. } => {
            let q = match host.parse::<IpAddr>() {
                Ok(ip) => RouteQuery::new(None, Some(ip)),
                Err(_) => RouteQuery::new(Some(host.clone()), None),
            };
            pins.is_pinned_query(&q)
        }
        UserRuleCondition::IpCidr { cidr } => IpCidr::parse(cidr).is_some_and(|c| {
            c.contains(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))
                || c.contains(IpAddr::V6(std::net::Ipv6Addr::LOCALHOST))
        }),
        UserRuleCondition::ServicePack { id } => matches!(id.as_str(), "openai" | "claude" | "ai"),
        _ => false,
    }
}

fn parse_nl_prompt(
    trimmed: &str,
    explicit_outbound: Option<&str>,
    include_children: bool,
    explicit_exe: Option<&str>,
) -> Result<(UserRuleCondition, String, String, Option<String>), GuardrailError> {
    let tokens: Vec<&str> = trimmed
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '，' | '；' | '。'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return Err(GuardrailError::invalid_argument("prompt", "empty prompt"));
    }

    let mut outbound: Option<String> = explicit_outbound.map(str::to_string);
    let (mut is_app, mut is_service, mut arrow_pos) = (false, false, None);
    let mut target_tokens: Vec<String> = Vec::new();
    let mut sanitized_parts: Vec<String> = Vec::with_capacity(tokens.len());

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        let low = tok.to_ascii_lowercase();
        sanitized_parts.push(sanitize_prompt_token(tok));

        if matches!(
            low.as_str(),
            "block" | "reject" | "deny" | "屏蔽" | "拦截" | "阻断" | "禁止" | "拉黑"
        ) {
            outbound.get_or_insert_with(|| "reject".to_string());
        } else if matches!(
            low.as_str(),
            "direct" | "bypass" | "直连" | "绕过" | "不走代理"
        ) {
            outbound.get_or_insert_with(|| "direct".to_string());
        } else if matches!(
            low.as_str(),
            "via" | "through" | "use" | "to" | "走" | "通过" | "代理到" | "路由到"
        ) {
            if let Some(&next) = tokens.get(i + 1) {
                sanitized_parts.push(sanitize_prompt_token(next));
                outbound.get_or_insert_with(|| next.to_string());
                i += 2;
                continue;
            }
        } else if matches!(low.as_str(), "route" | "rule" | "把" | "将" | "让") {
            // Skip filler verbs.
        } else if matches!(low.as_str(), "app" | "process" | "应用" | "进程" | "程序") {
            is_app = true;
        } else if matches!(
            low.as_str(),
            "service" | "pack" | "service_pack" | "服务" | "服务包"
        ) {
            is_service = true;
        } else if tok == "->" || tok == "访问" {
            arrow_pos = Some(target_tokens.len());
        } else if let Some(stem) = tok
            .strip_suffix("应用")
            .or_else(|| tok.strip_suffix("进程"))
            && !stem.is_empty()
        {
            is_app = true;
            target_tokens.push(stem.to_string());
        } else {
            target_tokens.push(tok.to_string());
        }
        i += 1;
    }

    let outbound_str = outbound.ok_or_else(|| {
        GuardrailError::invalid_argument(
            "outbound",
            "unable to infer outbound from prompt (use 'via <node>', 'direct', or 'block')",
        )
    })?;
    let sanitized_prompt = sanitized_parts.join(" ");

    if let Some(pos) = arrow_pos
        && pos >= 1
        && target_tokens.len() > pos
    {
        let cond = UserRuleCondition::ProcessAndTarget {
            process: validate_process_name(&target_tokens[pos - 1])?,
            target_host: parse_target_endpoint(&target_tokens[pos])?.host,
        };
        return Ok((cond, outbound_str, sanitized_prompt, None));
    }

    let target = target_tokens.first().ok_or_else(|| {
        GuardrailError::invalid_argument("prompt", "unable to extract rule target")
    })?;

    if is_app {
        let name = validate_process_name(target)?;
        let exe = explicit_exe
            .map(str::to_string)
            .or_else(|| Some(name.clone()));
        let cond = UserRuleCondition::AppProcess {
            name_or_bundle: name,
            include_children,
        };
        return Ok((cond, outbound_str, sanitized_prompt, exe));
    }
    if is_service {
        let id = target.trim().to_ascii_lowercase();
        let pack = lookup_service_pack(&id).ok_or_else(|| {
            GuardrailError::invalid_argument(
                "condition.id",
                &format!("unknown service pack '{id}'"),
            )
        })?;
        return Ok((
            UserRuleCondition::ServicePack {
                id: pack.id.to_string(),
            },
            outbound_str,
            sanitized_prompt,
            None,
        ));
    }
    Ok((
        classify_target_token(target)?,
        outbound_str,
        sanitized_prompt,
        None,
    ))
}

fn classify_target_token(target: &str) -> Result<UserRuleCondition, GuardrailError> {
    if target.contains('/') && !target.contains("://") && IpCidr::parse(target).is_some() {
        return Ok(UserRuleCondition::IpCidr {
            cidr: target.to_string(),
        });
    }
    if let Ok(ip) = target.parse::<IpAddr>() {
        let cidr = match ip {
            IpAddr::V4(_) => format!("{ip}/32"),
            IpAddr::V6(_) => format!("{ip}/128"),
        };
        return Ok(UserRuleCondition::IpCidr { cidr });
    }
    if !target.contains('.')
        && !target.contains(':')
        && !target.contains('/')
        && let Some(pack) = lookup_service_pack(&target.trim().to_ascii_lowercase())
    {
        return Ok(UserRuleCondition::ServicePack {
            id: pack.id.to_string(),
        });
    }
    let cleaned = target.trim_start_matches("*.").trim_start_matches('.');
    let ep = parse_target_endpoint(cleaned)?;
    let has_path = ep.path.as_deref().is_some_and(|p| p != "/");
    if ep.explicit_port.is_some() || has_path {
        return Ok(UserRuleCondition::ApiEndpoint {
            host: ep.host,
            port: ep.explicit_port,
            path_prefix: if has_path { ep.path } else { None },
        });
    }
    if ep.host.parse::<IpAddr>().is_ok() || contains_forbidden_host_char(&ep.host) {
        return Err(GuardrailError::invalid_argument(
            "prompt",
            "invalid domain target",
        ));
    }
    Ok(UserRuleCondition::DomainSuffix { domain: ep.host })
}

fn sanitize_prompt_token(tok: &str) -> String {
    if (tok.contains("://") || tok.contains('@') || tok.contains('?') || tok.contains('#'))
        && let Ok(ep) = parse_target_endpoint(tok)
    {
        let mut out = ep.host;
        if let Some(p) = ep.explicit_port {
            out.push(':');
            out.push_str(&p.to_string());
        }
        if let Some(path) = ep.path
            && path != "/"
        {
            out.push_str(&path);
        }
        return out;
    }
    tok.to_string()
}
