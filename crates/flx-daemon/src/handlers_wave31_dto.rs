//! Shared strict DTOs, query validators, trust guards, and error mappers for Wave 31A-Core RPCs.

#[path = "handlers_wave31_util.rs"]
mod util;

use flx_core::{ClientPlane, GuardrailError, JsonObj, OutagePolicy, OutboundGroupStrategy};
use serde_json::Value;

pub(crate) use self::util::{
    audit_and_ok, check_trusted_read, map_circle_err, map_group_err, validate_active_exits_query,
};

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

fn parse_enum<T: Default>(
    obj: &JsonObj<'_>,
    key: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<T, GuardrailError> {
    match obj.opt_str(key)? {
        None => Ok(T::default()),
        Some(s) => parse(&s).ok_or_else(|| GuardrailError::invalid_argument(key, "invalid enum")),
    }
}

fn exact_strategy(s: &str) -> Option<OutboundGroupStrategy> {
    match s {
        "fastest" => Some(OutboundGroupStrategy::Fastest),
        "failover" => Some(OutboundGroupStrategy::Failover),
        "load_balance" => Some(OutboundGroupStrategy::LoadBalance),
        _ => None,
    }
}

fn exact_outage(s: &str) -> Option<OutagePolicy> {
    match s {
        "strict_hold" => Some(OutagePolicy::StrictHold),
        "fallback_default" => Some(OutagePolicy::FallbackDefault),
        _ => None,
    }
}

fn exact_plane(s: &str) -> Option<ClientPlane> {
    match s {
        "ori" => Some(ClientPlane::Ori),
        "emo" => Some(ClientPlane::Emo),
        "flx" => Some(ClientPlane::Flx),
        "mgo" => Some(ClientPlane::Mgo),
        "sen" => Some(ClientPlane::Sen),
        "user" => Some(ClientPlane::User),
        _ => None,
    }
}

pub(crate) trait StrictJsonDto: Sized {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError>;
}

#[derive(Debug)]
pub(crate) struct EmptyDto {}
impl StrictJsonDto for EmptyDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        obj.deny_unknown(&[], RPC_META_KEYS)?;
        Ok(Self {})
    }
}

#[derive(Debug)]
pub(crate) struct CreateCircleDto {
    pub(crate) circle_id: String,
    pub(crate) display_name: String,
}
impl StrictJsonDto for CreateCircleDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        obj.deny_unknown(&["circle_id", "display_name"], RPC_META_KEYS)?;
        Ok(Self {
            circle_id: obj.req_str("circle_id")?,
            display_name: obj.req_str("display_name")?,
        })
    }
}

#[derive(Debug)]
pub(crate) struct ToggleCircleDto {
    pub(crate) circle_id: String,
    pub(crate) enabled: bool,
}
impl StrictJsonDto for ToggleCircleDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        obj.deny_unknown(&["circle_id", "enabled"], RPC_META_KEYS)?;
        Ok(Self {
            circle_id: obj.req_str("circle_id")?,
            enabled: obj.req_bool("enabled")?,
        })
    }
}

#[derive(Debug)]
pub(crate) struct SetVpnShareDto {
    pub(crate) circle_id: String,
    pub(crate) mode: String,
    pub(crate) target_group_id: Option<String>,
}
impl StrictJsonDto for SetVpnShareDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        obj.deny_unknown(&["circle_id", "mode", "target_group_id"], RPC_META_KEYS)?;
        Ok(Self {
            circle_id: obj.req_str("circle_id")?,
            mode: obj.req_str("mode")?,
            target_group_id: obj.opt_str("target_group_id")?,
        })
    }
}

#[derive(Debug)]
pub(crate) struct AddBridgeDto {
    pub(crate) src_circle: String,
    pub(crate) src_peer: String,
    pub(crate) dst_circle: String,
    pub(crate) dst_peer: String,
    pub(crate) dst_port: u16,
}
impl StrictJsonDto for AddBridgeDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        obj.deny_unknown(
            &[
                "src_circle",
                "src_peer",
                "dst_circle",
                "dst_peer",
                "dst_port",
            ],
            RPC_META_KEYS,
        )?;
        Ok(Self {
            src_circle: obj.req_str("src_circle")?,
            src_peer: obj.req_str("src_peer")?,
            dst_circle: obj.req_str("dst_circle")?,
            dst_peer: obj.req_str("dst_peer")?,
            dst_port: obj.req_u16("dst_port")?,
        })
    }
}

#[derive(Debug)]
pub(crate) struct UpsertGroupDto {
    pub(crate) group_id: String,
    pub(crate) name: String,
    pub(crate) enabled: bool,
    pub(crate) node_ids: Vec<String>,
    pub(crate) strategy: OutboundGroupStrategy,
    pub(crate) outage_policy: OutagePolicy,
    pub(crate) bindings: Vec<String>,
}
impl StrictJsonDto for UpsertGroupDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        const KEYS: &[&str] = &[
            "group_id",
            "name",
            "enabled",
            "node_ids",
            "strategy",
            "outage_policy",
            "bindings",
        ];
        obj.deny_unknown(KEYS, RPC_META_KEYS)?;
        Ok(Self {
            group_id: obj.req_str("group_id")?,
            name: obj.req_str("name")?,
            enabled: obj.opt_bool("enabled")?.unwrap_or(true),
            node_ids: obj.req_str_vec("node_ids")?,
            strategy: parse_enum(obj, "strategy", exact_strategy)?,
            outage_policy: parse_enum(obj, "outage_policy", exact_outage)?,
            bindings: obj.opt_str_vec("bindings")?.unwrap_or_default(),
        })
    }
}

#[derive(Debug)]
pub(crate) struct ToggleGroupDto {
    pub(crate) group_id: String,
    pub(crate) enabled: bool,
}
impl StrictJsonDto for ToggleGroupDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        obj.deny_unknown(&["group_id", "enabled"], RPC_META_KEYS)?;
        Ok(Self {
            group_id: obj.req_str("group_id")?,
            enabled: obj.req_bool("enabled")?,
        })
    }
}

#[derive(Debug)]
pub(crate) struct DeleteGroupDto {
    pub(crate) group_id: String,
}
impl StrictJsonDto for DeleteGroupDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        obj.deny_unknown(&["group_id"], RPC_META_KEYS)?;
        Ok(Self {
            group_id: obj.req_str("group_id")?,
        })
    }
}

#[derive(Debug)]
pub(crate) struct SelectPoolDto {
    pub(crate) node_ids: Vec<String>,
    pub(crate) strategy: OutboundGroupStrategy,
    pub(crate) outage_policy: OutagePolicy,
    pub(crate) enabled: bool,
}
impl StrictJsonDto for SelectPoolDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        obj.deny_unknown(
            &["node_ids", "strategy", "outage_policy", "enabled"],
            RPC_META_KEYS,
        )?;
        Ok(Self {
            node_ids: obj.req_str_vec("node_ids")?,
            strategy: parse_enum(obj, "strategy", exact_strategy)?,
            outage_policy: parse_enum(obj, "outage_policy", exact_outage)?,
            enabled: obj.opt_bool("enabled")?.unwrap_or(true),
        })
    }
}

/// Strict RPC query DTO for `route.active_exits` — omits `isolation` to prevent forgery.
#[derive(Debug)]
pub(crate) struct ActiveExitsQueryDto {
    pub(crate) app_process: Option<String>,
    pub(crate) domain: Option<String>,
    pub(crate) api_path: Option<String>,
    pub(crate) dst_port: Option<u16>,
    pub(crate) client_plane: ClientPlane,
    pub(crate) ai_actor: bool,
    pub(crate) src_circle: Option<String>,
    pub(crate) dst_circle: Option<String>,
    pub(crate) src_peer: Option<String>,
    pub(crate) dst_peer: Option<String>,
    pub(crate) flow_key: Option<String>,
}

#[derive(Debug)]
pub(crate) struct ActiveExitsDto {
    pub(crate) query: Option<ActiveExitsQueryDto>,
}
impl StrictJsonDto for ActiveExitsDto {
    fn from_json_obj(obj: &JsonObj<'_>) -> Result<Self, GuardrailError> {
        const QKEYS: &[&str] = &[
            "app_process",
            "domain",
            "api_path",
            "dst_port",
            "client_plane",
            "ai_actor",
            "src_circle",
            "dst_circle",
            "src_peer",
            "dst_peer",
            "flow_key",
        ];
        obj.deny_unknown(&["query"], RPC_META_KEYS)?;
        let query = match obj.get("query") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let q = JsonObj::from_value(v, false)?;
                q.deny_unknown(QKEYS, &[])?;
                Some(ActiveExitsQueryDto {
                    app_process: q.opt_str("app_process")?,
                    domain: q.opt_str("domain")?,
                    api_path: q.opt_str("api_path")?,
                    dst_port: q.opt_u16("dst_port")?,
                    client_plane: parse_enum(&q, "client_plane", exact_plane)?,
                    ai_actor: q.opt_bool("ai_actor")?.unwrap_or(false),
                    src_circle: q.opt_str("src_circle")?,
                    dst_circle: q.opt_str("dst_circle")?,
                    src_peer: q.opt_str("src_peer")?,
                    dst_peer: q.opt_str("dst_peer")?,
                    flow_key: q.opt_str("flow_key")?,
                })
            }
        };
        Ok(Self { query })
    }
}

/// Parse Wave 31 RPC params strictly from `&Value` without serde `from_value` bloat.
pub(crate) fn parse_strict_params<T: StrictJsonDto>(
    p: &Value,
    allow_null: bool,
) -> Result<T, GuardrailError> {
    T::from_json_obj(&JsonObj::from_value(p, allow_null)?)
}
