//! Ultra-compact CLI argument parser for `flxctl brain ...` (Wave 46 `sovereign.brain.v1`).
//! Parses directly into `(method, Value)` via a single shared flag loop (zero enum/builder bloat).

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, req_pos, split_flag, unexpected_flag};

const M_ISSUE: u8 = 2;
const M_REVOKE: u8 = 3;
const M_VERIFY: u8 = 4;
const M_DEV_REVOKE: u8 = 5;

const METHODS_STR: &str = "\
sync-status:brain.sync.status\n\
route-model:brain.route_model\n\
lease-issue:brain.lease.issue\n\
lease-revoke:brain.lease.revoke\n\
lease-verify:brain.lease.verify\n\
device-revoke:brain.device.revoke";

const STR_FLAGS_STR: &str = "\
1:--model:model\n\
4:--model:model\n\
1:--endpoint:endpoint\n\
1:--override:override_mode\n\
1:--override-mode:override_mode\n\
1:--group:outbound_group_id\n\
1:--group-id:outbound_group_id\n\
1:--outbound-group-id:outbound_group_id\n\
1:--scope:scope\n\
2:--kind:kind\n\
2:--subject:subject_id\n\
2:--subject-id:subject_id\n\
2:--device-id:device_id\n\
2:--parent-device-id:parent_device_id\n\
2:--api-slot:api_slot_id\n\
2:--circle-id:circle_id\n\
5:--circle-id:circle_id\n\
3:--reason:reason\n\
5:--reason:reason\n\
4:--lease-token:token\n\
4:--target-url:target_url";

const BOOL_FLAGS_STR: &str = "\
1:--privacy-sensitive:privacy_sensitive:1\n\
2:--allow-tools:pure_inference_no_tools:0\n\
4:--request-tools:request_tools:1\n\
4:--request-shell:request_shell:1\n\
4:--request-fs:request_filesystem:1\n\
4:--request-raw-key:request_raw_key:1";

fn lookup_str_flag(mid: u8, flag: &str) -> Option<&'static str> {
    for line in STR_FLAGS_STR.split('\n') {
        let mut p = line.split(':');
        if p.next()?.parse::<u8>().ok()? == mid && p.next()? == flag {
            return p.next();
        }
    }
    None
}

fn lookup_bool_flag(mid: u8, flag: &str) -> Option<(&'static str, bool)> {
    for line in BOOL_FLAGS_STR.split('\n') {
        let mut p = line.split(':');
        if p.next()?.parse::<u8>().ok()? == mid && p.next()? == flag {
            return Some((p.next()?, p.next()? == "1"));
        }
    }
    None
}

#[inline(never)]
pub(crate) fn parse_brain_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err("error: missing subcommand for 'brain'"));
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
    let mut models: Vec<Value> = Vec::new();
    let mut targets: Vec<Value> = Vec::new();
    let (mut has_kind, mut has_subject, mut has_token) = (false, false, false);
    let (mut max_calls, mut ttl_secs, mut consume) = (10u32, 300u64, true);

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        if let Some(key) = lookup_str_flag(mid, f) {
            has_kind |= key == "kind";
            has_subject |= key == "subject_id";
            has_token |= key == "token";
            pairs.push((key, Value::String(cur.take_val(f, v)?)));
        } else if let Some((key, bval)) = lookup_bool_flag(mid, f) {
            pairs.push((key, Value::Bool(bval)));
        } else if mid == M_ISSUE && f == "--model" {
            models.push(Value::String(cur.take_val(f, v)?));
        } else if mid == M_ISSUE && f == "--target" {
            targets.push(Value::String(cur.take_val(f, v)?));
        } else if mid == M_ISSUE && f == "--max-calls" {
            max_calls = cur.take_num(f, v)?;
        } else if mid == M_ISSUE && f == "--ttl-secs" {
            ttl_secs = cur.take_num(f, v)?;
        } else if mid == M_ISSUE && f == "--rate-limit" {
            pairs.push((
                "rate_limit_per_min",
                Value::from(cur.take_num::<u32>(f, v)?),
            ));
        } else if mid == M_VERIFY && f == "--no-consume" {
            consume = false;
        } else {
            return Err(unexpected_flag(tok));
        }
    }

    if matches!(mid, M_ISSUE | M_REVOKE | M_DEV_REVOKE) {
        pairs.push(("actor_kind", Value::String("human".to_string())));
        pairs.push(("actor_id", Value::String("cli".to_string())));
    }
    match mid {
        M_ISSUE => {
            if !has_kind || !has_subject {
                return Err(CliParseError::err(
                    "error: missing required --kind or --subject",
                ));
            }
            pairs.push(("max_calls", Value::from(max_calls)));
            pairs.push(("ttl_secs", Value::from(ttl_secs)));
            if !models.is_empty() {
                pairs.push(("allowed_models", Value::Array(models)));
            }
            if !targets.is_empty() {
                pairs.push(("allowed_targets", Value::Array(targets)));
            }
        }
        M_REVOKE | M_DEV_REVOKE => {
            let key = if mid == M_REVOKE {
                "lease_id"
            } else {
                "device_id"
            };
            pairs.push((key, Value::String(req_pos(&mut pos, key)?)));
        }
        M_VERIFY => {
            if !has_token {
                return Err(CliParseError::err("error: missing required --lease-token"));
            }
            pairs.push(("consume", Value::Bool(consume)));
        }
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
