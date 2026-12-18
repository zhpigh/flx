//! Strict DTO parsing, validation, and verdict formatting for `circle.exit_failover` (Wave 79C).

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj, is_valid_identifier_slug, is_valid_peer_id, jval};
use flx_mesh::{
    CircleExitVerdict, CircleView, ExitFailoverEvent, VpnSharePolicy, validate_circle_slug,
};
use serde_json::Value;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

const EXIT_FAILOVER_KEYS: &[&str] = &[
    "action",
    "circle_id",
    "requester_peer_id",
    "peer_id",
    "mode",
    "target_group_id",
    "priority",
    "healthy",
    "rtt_ms",
];

#[derive(Debug)]
pub(crate) struct ExitFailoverDto {
    pub(crate) action: String,
    pub(crate) circle_id: Option<String>,
    pub(crate) requester_peer_id: Option<String>,
    pub(crate) peer_id: Option<String>,
    pub(crate) mode: Option<String>,
    pub(crate) target_group_id: Option<String>,
    pub(crate) priority: Option<u16>,
    pub(crate) healthy: Option<bool>,
    pub(crate) rtt_ms: Option<u32>,
}

fn parse_u32_opt(obj: &JsonObj<'_>, key: &str) -> Result<Option<u32>, GuardrailError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|x| u32::try_from(x).ok())
            .map(Some)
            .ok_or_else(|| GuardrailError::invalid_argument(key, "expected u32")),
    }
}

pub(crate) fn parse_exit_failover_dto(p: &Value) -> Result<ExitFailoverDto, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(EXIT_FAILOVER_KEYS, RPC_META_KEYS)?;
    let action = match obj.opt_str("action")? {
        None => "resolve".to_string(),
        Some(raw) => {
            if raw.is_empty() || raw.trim() != raw {
                return Err(GuardrailError::invalid_argument(
                    "action",
                    "action must not be empty or contain surrounding whitespace",
                ));
            }
            raw.to_ascii_lowercase()
        }
    };
    Ok(ExitFailoverDto {
        action,
        circle_id: obj.opt_str("circle_id")?,
        requester_peer_id: obj.opt_str("requester_peer_id")?,
        peer_id: obj.opt_str("peer_id")?,
        mode: obj.opt_str("mode")?,
        target_group_id: obj.opt_str("target_group_id")?,
        priority: obj.opt_u16("priority")?,
        healthy: obj.opt_bool("healthy")?,
        rtt_ms: parse_u32_opt(&obj, "rtt_ms")?,
    })
}

pub(crate) fn validate_circle_arg(raw: Option<&str>) -> Result<String, GuardrailError> {
    let cid =
        raw.ok_or_else(|| GuardrailError::invalid_argument("circle_id", "missing circle_id"))?;
    validate_circle_slug(cid).map_err(|m| GuardrailError::invalid_argument("circle_id", m))
}

pub(crate) fn validate_peer_arg(
    field: &'static str,
    raw: Option<&str>,
) -> Result<String, GuardrailError> {
    let pid = raw.ok_or_else(|| GuardrailError::invalid_argument(field, "missing peer_id"))?;
    if !is_valid_peer_id(pid) {
        return Err(GuardrailError::invalid_argument(field, "invalid peer_id"));
    }
    Ok(pid.to_string())
}

pub(crate) fn parse_share_policy(
    dto: &ExitFailoverDto,
    circle: Option<CircleView>,
) -> Result<VpnSharePolicy, GuardrailError> {
    match (&dto.mode, &dto.target_group_id) {
        (None, None) => {
            let pol = circle
                .map(|c| c.vpn_share_policy)
                .unwrap_or(VpnSharePolicy::Disabled);
            if pol.target_group_id().is_none() {
                return Err(GuardrailError::invalid_argument(
                    "mode",
                    "circle vpn_share_policy is disabled; provide mode and target_group_id",
                ));
            }
            Ok(pol)
        }
        (Some(m), Some(gid)) => {
            if !is_valid_identifier_slug(gid) {
                return Err(GuardrailError::invalid_argument(
                    "target_group_id",
                    "invalid target_group_id slug",
                ));
            }
            match m.as_str() {
                "exit_only" => Ok(VpnSharePolicy::ExitOnly {
                    target_group_id: gid.clone(),
                }),
                "full_sub_sync" => Ok(VpnSharePolicy::FullSubSync {
                    target_group_id: gid.clone(),
                }),
                _ => Err(GuardrailError::invalid_argument(
                    "mode",
                    "mode must be exit_only or full_sub_sync",
                )),
            }
        }
        _ => Err(GuardrailError::invalid_argument(
            "mode",
            "mode and target_group_id must both be provided or both omitted",
        )),
    }
}

pub(crate) fn build_verdict_facts(
    sv: u64,
    action: &str,
    verdict: &CircleExitVerdict,
    events: &[ExitFailoverEvent],
) -> Value {
    let latest_event = events.last();
    match verdict {
        CircleExitVerdict::Selected {
            circle_id,
            exit_peer_id,
            exit_virtual_ip,
            target_group_id,
            mode,
            exposes_subscription_secrets,
            failover_occurred,
            previous_exit_peer_id,
        } => {
            let failover_reason = if *failover_occurred {
                latest_event
                    .filter(|e| e.circle_id == *circle_id && e.to_peer_id == *exit_peer_id)
                    .map(|e| jval(&e.reason))
                    .unwrap_or(Value::Null)
            } else {
                Value::Null
            };
            json!({
                "state_version": sv,
                "action": action,
                "circle_id": circle_id,
                "circle_isolated": true,
                "verdict": "selected",
                "selected_exit_peer_id": exit_peer_id,
                "exit_virtual_ip": exit_virtual_ip.to_string(),
                "target_group_id": target_group_id,
                "mode": mode,
                "exposes_subscription_secrets": exposes_subscription_secrets,
                "failover_occurred": failover_occurred,
                "previous_exit_peer_id": previous_exit_peer_id,
                "failover_reason": failover_reason,
                "recent_events": jval(&events),
            })
        }
        CircleExitVerdict::NoAvailableExit {
            circle_id,
            reason,
            cleared_previous_exit,
        } => json!({
            "state_version": sv,
            "action": action,
            "circle_id": circle_id,
            "circle_isolated": true,
            "verdict": "no_available_exit",
            "selected_exit_peer_id": Value::Null,
            "failover_occurred": false,
            "failover_reason": jval(reason),
            "deny_reason": jval(reason),
            "cleared_previous_exit": cleared_previous_exit,
            "recent_events": jval(&events),
        }),
    }
}
