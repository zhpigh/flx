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

const METHODS: &[(&str, &str)] = &[
    ("schema", "config.schema"),
    ("get", "config.get"),
    ("preview", "config.preview"),
    ("token", "config.issue_token"),
    ("set", "config.set"),
    ("reset", "config.reset"),
    ("overrides", "config.overrides"),
    ("audit", "config.audit"),
    ("confirm", "config.confirm"),
    ("undo", "config.undo"),
    ("rollback", "config.rollback"),
];

const STR_FLAGS: &[(u8, &str, &str)] = &[
    (M_SCHEMA, "--query", "query"),
    (M_SCHEMA, "--kind", "kind"),
    (M_TOKEN, "--ops-hash", "ops_hash"),
    (M_TOKEN, "--risk", "risk"),
    (M_SET, "--reason", "reason"),
    (M_RESET, "--reason", "reason"),
    (M_SET, "--actor", "actor_kind"),
    (M_RESET, "--actor", "actor_kind"),
    (M_UNDO, "--actor", "actor_kind"),
    (M_ROLLBACK, "--actor", "actor_kind"),
    (M_SET, "--actor-id", "actor_id"),
    (M_RESET, "--actor-id", "actor_id"),
    (M_SET, "--confirm-token", "confirm_token"),
    (M_RESET, "--confirm-token", "confirm_token"),
    (M_UNDO, "--confirm-token", "confirm_token"),
    (M_ROLLBACK, "--confirm-token", "confirm_token"),
    (M_AUDIT, "--actor-kind", "actor_kind"),
    (M_AUDIT, "--risk-min", "risk_min"),
    (M_AUDIT, "--status", "status"),
    (M_AUDIT, "--keyword", "keyword"),
];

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
    let Some((mid, &(_, method))) = METHODS
        .iter()
        .enumerate()
        .find(|&(_, &(name, _))| name == sub.as_str())
    else {
        return Err(unexpected_flag(sub));
    };
    let mid = mid as u8;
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
        if let Some(&(_, _, key)) = STR_FLAGS.iter().find(|&&(m, fl, _)| m == mid && fl == f) {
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
    Ok(Commands::Config { method, params })
}
