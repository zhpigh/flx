//! Ultra-compact CLI parser for `flxctl config ...` (Wave 54A `sovereign.dual-iceberg.v1`).
//! Parses directly into `(method, Value)` via a single shared table-driven loop.

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, req_pos, split_flag, unexpected_flag};

const M_SCHEMA: u8 = 0;
const M_GET: u8 = 1;
const M_PREVIEW: u8 = 2;
const M_TOKEN: u8 = 3;
const M_SET: u8 = 4;
const M_RESET: u8 = 5;
const M_OVERRIDES: u8 = 6;
const M_AUDIT: u8 = 7;
const M_CONFIRM: u8 = 8;
const M_UNDO: u8 = 9;
const M_ROLLBACK: u8 = 10;

const METHODS_STR: &str = "\
schema:config.schema\n\
get:config.get\n\
preview:config.preview\n\
token:config.issue_token\n\
set:config.set\n\
reset:config.reset\n\
overrides:config.overrides\n\
audit:config.audit\n\
confirm:config.confirm\n\
undo:config.undo\n\
rollback:config.rollback";

const STR_FLAGS_STR: &str = "\
0:--query:query\n\
0:--kind:kind\n\
3:--ops-hash:ops_hash\n\
3:--risk:risk\n\
4:--reason:reason\n\
5:--reason:reason\n\
4:--actor:actor_kind\n\
5:--actor:actor_kind\n\
9:--actor:actor_kind\n\
10:--actor:actor_kind\n\
4:--actor-id:actor_id\n\
5:--actor-id:actor_id\n\
4:--confirm-token:confirm_token\n\
5:--confirm-token:confirm_token\n\
9:--confirm-token:confirm_token\n\
10:--confirm-token:confirm_token\n\
7:--actor-kind:actor_kind\n\
7:--risk-min:risk_min\n\
7:--status:status\n\
7:--keyword:keyword";

fn lookup_str_flag(mid: u8, flag: &str) -> Option<&'static str> {
    for line in STR_FLAGS_STR.split('\n') {
        let mut p = line.split(':');
        if p.next()?.parse::<u8>().ok()? == mid && p.next()? == flag {
            return p.next();
        }
    }
    None
}

#[inline(never)]
fn parse_cli_scalar(raw: &str) -> Value {
    let t = raw.trim();
    if t == "true" {
        return Value::Bool(true);
    }
    if t == "false" {
        return Value::Bool(false);
    }
    if let Ok(n) = t.parse::<i64>() {
        return Value::from(n);
    }
    if (t.starts_with('[') || t.starts_with('{') || t.starts_with('"'))
        && let Ok(v) = serde_json::from_str::<Value>(t)
    {
        return v;
    }
    Value::String(t.to_string())
}

#[inline(never)]
pub(crate) fn parse_config_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'config' (schema|get|preview|token|set|reset|overrides|audit|confirm|undo|rollback)",
        ));
    };
    let Some((mid, method)) = METHODS_STR.split('\n').enumerate().find_map(|(idx, line)| {
        let (name, m) = line.split_once(':')?;
        (name == sub.as_str()).then_some((idx as u8, m))
    }) else {
        return Err(unexpected_flag(sub));
    };
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut pairs: Vec<(&'static str, Value)> = Vec::new();
    let mut has_actor = false;
    let mut has_actor_id = false;
    let mut has_ops_hash = false;

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        if let Some(key) = lookup_str_flag(mid, f) {
            has_actor |= key == "actor_kind";
            has_actor_id |= key == "actor_id";
            has_ops_hash |= key == "ops_hash";
            pairs.push((key, Value::String(cur.take_val(f, v)?)));
        } else if matches!(mid, M_SCHEMA | M_AUDIT) && f == "--limit" {
            pairs.push(("limit", Value::from(cur.take_num::<u64>(f, v)?)));
        } else if matches!(mid, M_SET | M_TOKEN) && f == "--ttl-sec" {
            pairs.push(("ttl_sec", Value::from(cur.take_num::<u64>(f, v)?)));
        } else if matches!(mid, M_SET | M_RESET | M_UNDO | M_ROLLBACK) && f == "--confirm" {
            pairs.push(("confirm", Value::Bool(true)));
        } else if matches!(mid, M_SET | M_RESET | M_UNDO | M_ROLLBACK) && f == "--force" {
            pairs.push(("force", Value::Bool(true)));
        } else {
            return Err(unexpected_flag(tok));
        }
    }

    if matches!(
        mid,
        M_TOKEN | M_SET | M_RESET | M_CONFIRM | M_UNDO | M_ROLLBACK
    ) {
        if !has_actor {
            pairs.push(("actor_kind", Value::String("human".to_string())));
        }
        if !has_actor_id {
            pairs.push(("actor_id", Value::String("cli".to_string())));
        }
    }

    match mid {
        M_GET | M_RESET => {
            if !pos.is_empty() {
                pairs.push(("key", Value::String(pos.remove(0))));
            }
        }
        M_PREVIEW | M_SET => {
            pairs.push(("key", Value::String(req_pos(&mut pos, "key")?)));
            let raw_val = req_pos(&mut pos, "value")?;
            pairs.push(("value", parse_cli_scalar(&raw_val)));
        }
        M_TOKEN => {
            if !has_ops_hash {
                return Err(CliParseError::err("error: missing required --ops-hash"));
            }
        }
        M_CONFIRM | M_UNDO | M_ROLLBACK => {
            pairs.push(("tx_id", Value::String(req_pos(&mut pos, "tx_id")?)));
        }
        M_SCHEMA | M_OVERRIDES | M_AUDIT => {}
        _ => {}
    }
    no_extra_pos(&pos)?;
    let params = if pairs.is_empty() {
        flx_core::json_empty_obj()
    } else {
        flx_core::json_obj(&mut pairs)
    };
    Ok(Commands::Rpc { method, params })
}
