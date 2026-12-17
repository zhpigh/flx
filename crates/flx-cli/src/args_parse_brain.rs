//! Ultra-compact CLI argument parser for `flxctl brain ...` (Wave 46 `sovereign.brain.v1`).
//! Parses directly into `(method, Value)` via a single shared flag loop (zero enum/builder bloat).

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, req_pos, split_flag, unexpected_flag};

const M_ROUTE: u8 = 1;
const M_ISSUE: u8 = 2;
const M_REVOKE: u8 = 3;
const M_VERIFY: u8 = 4;
const M_DEV_REVOKE: u8 = 5;

const METHODS: &[(&str, &str)] = &[
    ("sync-status", "brain.sync.status"),
    ("route-model", "brain.route_model"),
    ("lease-issue", "brain.lease.issue"),
    ("lease-revoke", "brain.lease.revoke"),
    ("lease-verify", "brain.lease.verify"),
    ("device-revoke", "brain.device.revoke"),
];

const STR_FLAGS: &[(u8, &str, &str)] = &[
    (M_ROUTE, "--model", "model"),
    (M_VERIFY, "--model", "model"),
    (M_ROUTE, "--endpoint", "endpoint"),
    (M_ROUTE, "--override", "override_mode"),
    (M_ROUTE, "--override-mode", "override_mode"),
    (M_ROUTE, "--group", "outbound_group_id"),
    (M_ROUTE, "--group-id", "outbound_group_id"),
    (M_ROUTE, "--outbound-group-id", "outbound_group_id"),
    (M_ROUTE, "--scope", "scope"),
    (M_ISSUE, "--kind", "kind"),
    (M_ISSUE, "--subject", "subject_id"),
    (M_ISSUE, "--subject-id", "subject_id"),
    (M_ISSUE, "--device-id", "device_id"),
    (M_ISSUE, "--parent-device-id", "parent_device_id"),
    (M_ISSUE, "--api-slot", "api_slot_id"),
    (M_ISSUE, "--circle-id", "circle_id"),
    (M_DEV_REVOKE, "--circle-id", "circle_id"),
    (M_REVOKE, "--reason", "reason"),
    (M_DEV_REVOKE, "--reason", "reason"),
    (M_VERIFY, "--lease-token", "token"),
    (M_VERIFY, "--target-url", "target_url"),
];

const BOOL_FLAGS: &[(u8, &str, &str, bool)] = &[
    (M_ROUTE, "--privacy-sensitive", "privacy_sensitive", true),
    (M_ISSUE, "--allow-tools", "pure_inference_no_tools", false),
    (M_VERIFY, "--request-tools", "request_tools", true),
    (M_VERIFY, "--request-shell", "request_shell", true),
    (M_VERIFY, "--request-fs", "request_filesystem", true),
    (M_VERIFY, "--request-raw-key", "request_raw_key", true),
];

#[inline(never)]
pub(crate) fn parse_brain_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err("error: missing subcommand for 'brain'"));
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
        if let Some(&(_, _, key)) = STR_FLAGS.iter().find(|&&(m, fl, _)| m == mid && fl == f) {
            has_kind |= key == "kind";
            has_subject |= key == "subject_id";
            has_token |= key == "token";
            pairs.push((key, Value::String(cur.take_val(f, v)?)));
        } else if let Some(&(_, _, key, bval)) = BOOL_FLAGS
            .iter()
            .find(|&&(m, fl, _, _)| m == mid && fl == f)
        {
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
    Ok(Commands::Brain { method, params })
}
