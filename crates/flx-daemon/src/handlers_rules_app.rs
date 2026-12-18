//! Wave 81A strict `deny_unknown` ingress helpers and `app_process` process-tree metadata
//! (`include_child_processes`, `executable_name`) for `rules.set` / `rules.list` / `rules.test`.

use std::collections::BTreeMap;

use flx_core::cjson as json;
use flx_core::{
    GuardrailError, JsonObj, UntrustedConditionDto, UntrustedNodePolicyDto, UserRouteRule,
    UserRuleCondition, jval,
};
use serde_json::Value;

use crate::tunnel::guard::contains_control_or_invisible;

pub(crate) const MAX_APP_RULE_META: usize = 512;
const MAX_EXEC_NAME_LEN: usize = 256;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

const RULES_SET_KEYS: &[&str] = &[
    "action",
    "id",
    "condition",
    "outbound",
    "enabled",
    "note",
    "reason",
    "order",
    "node_name",
    "node_policy",
    "mode_override",
    "allow_only",
    "direct_bypass",
    "node_policies",
    "include_child_processes",
    "executable_name",
];

const CONDITION_KEYS: &[&str] = &[
    "type",
    "id",
    "value",
    "domain",
    "cidr",
    "name_or_bundle",
    "include_children",
    "include_child_processes",
    "executable_name",
    "host",
    "port",
    "path_prefix",
    "path",
    "process",
    "target_host",
];

const NODE_POLICY_KEYS: &[&str] = &["mode_override", "allow_only", "direct_bypass"];

/// Enforce strict `deny_unknown` on the top-level `rules.set` params object.
pub(crate) fn deny_unknown_rules_set(obj: &JsonObj<'_>) -> Result<(), GuardrailError> {
    obj.deny_unknown(RULES_SET_KEYS, RPC_META_KEYS)
}

/// Validate an optional `executable_name` for an `app_process` rule.
pub(crate) fn validate_executable_name(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) || raw.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "executable_name",
            "executable_name must not contain control or invisible characters",
        ));
    }
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > MAX_EXEC_NAME_LEN {
        return Err(GuardrailError::invalid_argument(
            "executable_name",
            "executable_name must be a non-empty printable string (<= 256 bytes)",
        ));
    }
    Ok(trimmed)
}

fn merge_bool_alias(
    field: &'static str,
    first: Option<bool>,
    second: Option<bool>,
) -> Result<Option<bool>, GuardrailError> {
    match (first, second) {
        (Some(a), Some(b)) if a != b => Err(GuardrailError::invalid_argument(
            field,
            "conflicting include_children and include_child_processes values",
        )),
        (Some(a), _) => Ok(Some(a)),
        (None, b) => Ok(b),
    }
}

fn merge_exec_alias(
    first: Option<String>,
    second: Option<String>,
) -> Result<Option<String>, GuardrailError> {
    let f = first.map(|s| validate_executable_name(&s)).transpose()?;
    let s = second.map(|s| validate_executable_name(&s)).transpose()?;
    match (f, s) {
        (Some(a), Some(b)) if a != b => Err(GuardrailError::invalid_argument(
            "executable_name",
            "conflicting executable_name values in top-level and condition",
        )),
        (Some(a), _) => Ok(Some(a)),
        (None, b) => Ok(b),
    }
}

/// Strictly parse a single rule condition JSON object with `deny_unknown`, mapping
/// `include_child_processes` -> `include_children` (default `true`) and extracting optional
/// `executable_name`.
pub(crate) fn parse_strict_condition(
    v: &Value,
    top_include_children: Option<bool>,
    top_exec_name: Option<String>,
) -> Result<(UntrustedConditionDto, Option<String>), GuardrailError> {
    let obj = JsonObj::from_value(v, false)?;
    obj.deny_unknown(CONDITION_KEYS, &[])?;

    let cond_inc = obj.opt_bool("include_children")?;
    let cond_inc_proc = obj.opt_bool("include_child_processes")?;
    let merged_cond_inc = merge_bool_alias("include_child_processes", cond_inc, cond_inc_proc)?;
    let eff_inc = merge_bool_alias(
        "include_child_processes",
        merged_cond_inc,
        top_include_children,
    )?;
    let eff_exec = merge_exec_alias(obj.opt_str("executable_name")?, top_exec_name)?;

    let mut dto = UntrustedConditionDto::from_json_value(v)?;
    let kind_norm = dto.kind.trim().to_ascii_lowercase().replace('-', "_");
    let is_app = matches!(kind_norm.as_str(), "app_process" | "app" | "process");
    if is_app {
        dto.include_children = Some(eff_inc.unwrap_or(true));
        if dto.name_or_bundle.is_none()
            && dto.value.is_none()
            && let Some(ref exe) = eff_exec
        {
            dto.name_or_bundle = Some(exe.clone());
        }
    } else if eff_exec.is_some() || cond_inc_proc.is_some() || top_include_children.is_some() {
        return Err(GuardrailError::invalid_argument(
            "condition",
            "include_child_processes and executable_name are only valid for app_process rules",
        ));
    }
    Ok((dto, if is_app { eff_exec } else { None }))
}

/// Strictly parse a condition array (used for `allow_only` / `direct_bypass`).
pub(crate) fn parse_strict_condition_vec(
    obj: &JsonObj<'_>,
    key: &str,
) -> Result<Option<Vec<UntrustedConditionDto>>, GuardrailError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|item| parse_strict_condition(item, None, None).map(|(dto, _)| dto))
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(GuardrailError::invalid_argument(
            key,
            "expected condition array",
        )),
    }
}

/// Strictly parse a `NodePolicy` JSON object with `deny_unknown`.
pub(crate) fn parse_strict_node_policy(
    v: &Value,
) -> Result<UntrustedNodePolicyDto, GuardrailError> {
    let obj = JsonObj::from_value(v, false)?;
    obj.deny_unknown(NODE_POLICY_KEYS, &[])?;
    Ok(UntrustedNodePolicyDto {
        mode_override: obj.opt_str("mode_override")?,
        allow_only: parse_strict_condition_vec(&obj, "allow_only")?.unwrap_or_default(),
        direct_bypass: parse_strict_condition_vec(&obj, "direct_bypass")?.unwrap_or_default(),
    })
}

/// Serialize a `UserRouteRule` view while preserving all legacy fields (`include_children`) and
/// exposing Wave 81A `include_child_processes` + optional `executable_name` for `app_process` rules.
pub(crate) fn enrich_rule_view_json(
    rule: &UserRouteRule,
    exe_map: &BTreeMap<String, String>,
) -> Value {
    let mut val = jval(&rule.to_view());
    if let (
        UserRuleCondition::AppProcess {
            include_children, ..
        },
        Some(obj),
    ) = (&rule.condition, val.as_object_mut())
    {
        obj.insert("include_children".to_string(), json!(*include_children));
        obj.insert(
            "include_child_processes".to_string(),
            json!(*include_children),
        );
        if let Some(exe) = exe_map.get(&rule.id) {
            obj.insert("executable_name".to_string(), json!(exe));
        }
    }
    val
}

/// Enrich a list of `UserRouteRule` views for `rules.list` / `rules.set`.
pub(crate) fn enrich_rule_views_json(
    rules: &[UserRouteRule],
    exe_map: &BTreeMap<String, String>,
) -> Vec<Value> {
    rules
        .iter()
        .map(|r| enrich_rule_view_json(r, exe_map))
        .collect()
}
