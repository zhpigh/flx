//! Strict JSON-RPC parameter parsers (`deny_unknown` + `trim` + whitelist guards)
//! for `conn.list`, `conn.close`, `conn.close_all`, `conn.stats`, `network.roam`,
//! and `network.roam_status`.

use flx_core::routing::flow_diag::{
    QuickRuleAction, QuickRuleMatchKind, TimelineFilter, TimelineGroupBy,
};
use flx_core::{
    GuardrailError, JsonObj, UserRuleCondition, is_valid_identifier_slug, parse_target_endpoint,
    validate_process_name,
};
use serde_json::Value;

use crate::roam::{
    DEFAULT_PROBE_TIMEOUT_MS, MAX_PROBE_TIMEOUT_MS, MIN_PROBE_TIMEOUT_MS, RoamReason, RoamRequest,
};
use crate::sync_pipe::validate_circle_id;

use super::types::{
    ConnListFilter, ConnStateFilter, DEFAULT_CONN_LIST_LIMIT, MAX_CONN_HOST_LEN,
    MAX_CONN_LIST_LIMIT, MAX_CONN_META_LEN, is_forbidden_control_char,
};

use crate::handlers_util::RPC_META_KEYS;
const CONN_LIST_KEYS: &[&str] = &[
    "state",
    "outbound",
    "circle_id",
    "rule_type",
    "query",
    "limit",
];
const CONN_CLOSE_KEYS: &[&str] = &["id", "reason"];
const CONN_CLOSE_ALL_KEYS: &[&str] = &["outbound", "circle_id", "rule_type", "reason"];
const ROAM_KEYS: &[&str] = &[
    "reason",
    "circle_id",
    "close_stale_conns",
    "probe_timeout_ms",
    "egress_iface",
];

#[derive(Debug, Clone)]
pub(crate) struct ConnCloseAllInput {
    pub(crate) outbound: Option<String>,
    pub(crate) circle_id: Option<String>,
    pub(crate) rule_type: Option<String>,
    pub(crate) reason: String,
}

fn bad_arg(field: &str, detail: &str) -> GuardrailError {
    GuardrailError::invalid_argument(field, detail)
}

fn opt_clean_str(
    obj: &JsonObj<'_>,
    key: &str,
    max_len: usize,
) -> Result<Option<String>, GuardrailError> {
    let Some(raw) = obj.opt_str(key)? else {
        return Ok(None);
    };
    if raw.chars().any(is_forbidden_control_char) {
        return Err(bad_arg(
            key,
            "contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(bad_arg(key, "cannot be empty"));
    }
    if trimmed.len() > max_len {
        return Err(bad_arg(key, &format!("must be <= {max_len} bytes")));
    }
    Ok(Some(trimmed.to_string()))
}

fn opt_circle(obj: &JsonObj<'_>) -> Result<Option<String>, GuardrailError> {
    match opt_clean_str(obj, "circle_id", 64)? {
        Some(raw) => Ok(Some(validate_circle_id(&raw)?)),
        None => Ok(None),
    }
}

pub(crate) fn parse_conn_list(p: &Value) -> Result<ConnListFilter, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(CONN_LIST_KEYS, RPC_META_KEYS)?;

    let state = match opt_clean_str(&obj, "state", 16)? {
        None => ConnStateFilter::Active,
        Some(s) if s.eq_ignore_ascii_case("active") => ConnStateFilter::Active,
        Some(s) if s.eq_ignore_ascii_case("closed") => ConnStateFilter::Closed,
        Some(s) if s.eq_ignore_ascii_case("all") => ConnStateFilter::All,
        Some(_) => return Err(bad_arg("state", "state must be active, closed, or all")),
    };
    let outbound = opt_clean_str(&obj, "outbound", MAX_CONN_META_LEN)?;
    let circle_id = opt_circle(&obj)?;
    let rule_type = opt_clean_str(&obj, "rule_type", MAX_CONN_META_LEN)?;
    let query = opt_clean_str(&obj, "query", MAX_CONN_HOST_LEN)?;
    let limit_u64 = obj
        .opt_u64("limit")?
        .unwrap_or(DEFAULT_CONN_LIST_LIMIT as u64);
    if limit_u64 == 0 || limit_u64 > MAX_CONN_LIST_LIMIT as u64 {
        return Err(bad_arg(
            "limit",
            &format!("limit must be 1..={MAX_CONN_LIST_LIMIT}"),
        ));
    }

    Ok(ConnListFilter {
        state,
        outbound,
        circle_id,
        rule_type,
        query,
        limit: limit_u64 as usize,
    })
}

pub(crate) fn parse_conn_close(p: &Value) -> Result<(String, String), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(CONN_CLOSE_KEYS, RPC_META_KEYS)?;
    let id = opt_clean_str(&obj, "id", 64)?.ok_or_else(|| bad_arg("id", "id is required"))?;
    if !is_valid_identifier_slug(&id) {
        return Err(bad_arg("id", "id must be a valid connection slug"));
    }
    let reason = opt_clean_str(&obj, "reason", 256)?.unwrap_or_else(|| "conn.close".to_string());
    Ok((id, reason))
}

pub(crate) fn parse_conn_close_all(p: &Value) -> Result<ConnCloseAllInput, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(CONN_CLOSE_ALL_KEYS, RPC_META_KEYS)?;
    Ok(ConnCloseAllInput {
        outbound: opt_clean_str(&obj, "outbound", MAX_CONN_META_LEN)?,
        circle_id: opt_circle(&obj)?,
        rule_type: opt_clean_str(&obj, "rule_type", MAX_CONN_META_LEN)?,
        reason: opt_clean_str(&obj, "reason", 256)?.unwrap_or_else(|| "conn.close_all".to_string()),
    })
}

pub(crate) fn parse_empty_params(p: &Value) -> Result<(), GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(&[], RPC_META_KEYS)
}

pub(crate) fn parse_network_roam(p: &Value) -> Result<RoamRequest, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(ROAM_KEYS, RPC_META_KEYS)?;

    let reason = match obj.opt_str("reason")? {
        None => RoamReason::Manual,
        Some(raw) => {
            if raw.chars().any(is_forbidden_control_char) || raw.trim() != raw {
                return Err(bad_arg(
                    "reason",
                    "reason must be a trimmed whitelist value (interface_change|wake|manual)",
                ));
            }
            RoamReason::parse(&raw).ok_or_else(|| {
                bad_arg(
                    "reason",
                    "reason must be one of: interface_change, wake, manual",
                )
            })?
        }
    };
    let circle_id = opt_circle(&obj)?;
    let close_stale_conns = obj.opt_bool("close_stale_conns")?.unwrap_or(true);
    let probe_timeout_ms = obj
        .opt_u64("probe_timeout_ms")?
        .unwrap_or(DEFAULT_PROBE_TIMEOUT_MS);
    if !(MIN_PROBE_TIMEOUT_MS..=MAX_PROBE_TIMEOUT_MS).contains(&probe_timeout_ms) {
        return Err(bad_arg(
            "probe_timeout_ms",
            &format!("probe_timeout_ms must be {MIN_PROBE_TIMEOUT_MS}..={MAX_PROBE_TIMEOUT_MS}"),
        ));
    }

    let egress_iface = opt_clean_str(&obj, "egress_iface", 16)?;
    if let Some(ref iface) = egress_iface {
        let ok = iface.as_bytes()[0].is_ascii_alphabetic()
            && iface
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
        if !ok {
            return Err(bad_arg(
                "egress_iface",
                "egress_iface must be a valid interface name",
            ));
        }
    }

    Ok(RoamRequest {
        reason,
        circle_id,
        close_stale_conns,
        probe_timeout_ms,
        egress_iface,
    })
}

const TIMELINE_KEYS: &[&str] = &["group_by", "filter", "limit"];
const DIAGNOSE_KEYS: &[&str] = &["id", "host", "process_name"];
const QUICK_RULE_KEYS: &[&str] = &[
    "match_kind",
    "pattern",
    "action",
    "outbound",
    "include_child_processes",
];

pub(crate) struct QuickRuleParsed {
    pub(crate) condition: UserRuleCondition,
    pub(crate) action: QuickRuleAction,
    pub(crate) outbound_opt: Option<String>,
    pub(crate) note: String,
}

#[inline(never)]
pub(crate) fn parse_conn_timeline(
    p: &Value,
) -> Result<(TimelineGroupBy, TimelineFilter, usize), GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(TIMELINE_KEYS, RPC_META_KEYS)?;
    let group_by = match opt_clean_str(&obj, "group_by", 16)? {
        None => TimelineGroupBy::None,
        Some(raw) => TimelineGroupBy::parse(&raw)
            .ok_or_else(|| bad_arg("group_by", "must be app, process, domain, or none"))?,
    };
    let filter = match opt_clean_str(&obj, "filter", 16)? {
        None => TimelineFilter::All,
        Some(raw) => TimelineFilter::parse(&raw)
            .ok_or_else(|| bad_arg("filter", "must be all, slow, blocked, proxy, or direct"))?,
    };
    let limit = obj
        .opt_u64("limit")?
        .unwrap_or(DEFAULT_CONN_LIST_LIMIT as u64);
    if limit == 0 || limit > MAX_CONN_LIST_LIMIT as u64 {
        return Err(bad_arg(
            "limit",
            &format!("limit must be 1..={MAX_CONN_LIST_LIMIT}"),
        ));
    }
    Ok((group_by, filter, limit as usize))
}

pub(crate) type DiagnoseQueryArgs = (Option<String>, Option<String>, Option<String>);

#[inline(never)]
pub(crate) fn parse_conn_diagnose(p: &Value) -> Result<DiagnoseQueryArgs, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(DIAGNOSE_KEYS, RPC_META_KEYS)?;
    let id = match opt_clean_str(&obj, "id", 64)? {
        Some(s) if is_valid_identifier_slug(&s) => Some(s),
        Some(_) => return Err(bad_arg("id", "id must be a valid connection slug")),
        None => None,
    };
    let host = match opt_clean_str(&obj, "host", MAX_CONN_HOST_LEN)? {
        Some(raw) => Some(parse_target_endpoint(&raw)?.host),
        None => None,
    };
    let proc_name = match opt_clean_str(&obj, "process_name", MAX_CONN_META_LEN)? {
        Some(raw) => {
            Some(validate_process_name(&raw).map_err(|_| bad_arg("process_name", "invalid name"))?)
        }
        None => None,
    };
    if id.is_none() && host.is_none() && proc_name.is_none() {
        return Err(bad_arg(
            "id",
            "at least one of id, host, or process_name is required",
        ));
    }
    Ok((id, host, proc_name))
}

#[inline(never)]
pub(crate) fn parse_conn_quick_rule(p: &Value) -> Result<QuickRuleParsed, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(QUICK_RULE_KEYS, RPC_META_KEYS)?;
    let kind_raw = opt_clean_str(&obj, "match_kind", 16)?
        .ok_or_else(|| bad_arg("match_kind", "match_kind is required"))?;
    let match_kind = QuickRuleMatchKind::parse(&kind_raw)
        .ok_or_else(|| bad_arg("match_kind", "must be domain, process, or app"))?;
    let pattern = opt_clean_str(&obj, "pattern", MAX_CONN_HOST_LEN)?
        .ok_or_else(|| bad_arg("pattern", "pattern is required"))?;
    let action_raw = opt_clean_str(&obj, "action", 16)?
        .ok_or_else(|| bad_arg("action", "action is required"))?;
    let action = QuickRuleAction::parse(&action_raw)
        .ok_or_else(|| bad_arg("action", "must be direct, proxy, block, or exit"))?;
    let outbound_opt = opt_clean_str(&obj, "outbound", MAX_CONN_META_LEN)?;
    let include_children = obj.opt_bool("include_child_processes")?.unwrap_or(true);
    let condition = match match_kind {
        QuickRuleMatchKind::Domain => UserRuleCondition::DomainSuffix {
            domain: parse_target_endpoint(&pattern)?.host,
        },
        QuickRuleMatchKind::Process | QuickRuleMatchKind::App => {
            let clean = validate_process_name(&pattern)
                .map_err(|_| bad_arg("pattern", "invalid process/app name"))?;
            UserRuleCondition::AppProcess {
                name_or_bundle: clean,
                include_children,
            }
        }
    };
    Ok(QuickRuleParsed {
        condition,
        action,
        outbound_opt,
        note: format!("quick_rule:{kind_raw}:{action_raw}"),
    })
}
