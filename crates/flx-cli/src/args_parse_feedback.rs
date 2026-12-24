//! Compact table-driven argument parser for `flxctl feedback preview|bundle|friction|crash`.

use flx_core::cjson as json;
use serde_json::Value;

use crate::args::{CliParseError, Commands, FeedbackCommands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_table_value};

const PREVIEW_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--summary", "summary", FlagKind::Str),
    FlagSpec::new("--kind", "kind", FlagKind::Str),
    FlagSpec::new("--repro", "repro_steps", FlagKind::StrList),
    FlagSpec::new("--error-code", "error_code", FlagKind::Str),
    FlagSpec::new("--contact", "contact", FlagKind::Str),
    FlagSpec::new("--offline", "offline", FlagKind::ConstBool(true)),
];

const BUNDLE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--summary", "summary", FlagKind::Str),
    FlagSpec::new("--kind", "kind", FlagKind::Str),
    FlagSpec::new("--channel", "channel", FlagKind::Str),
    FlagSpec::new("--out-dir", "out_dir", FlagKind::Str),
    FlagSpec::new("--relay-url", "relay_url", FlagKind::Str),
    FlagSpec::new("--consent", "consent", FlagKind::ConstBool(true)),
    FlagSpec::new("--offline", "offline", FlagKind::ConstBool(true)),
];

const FRICTION_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--tool", "tool_or_cmd", FlagKind::Str),
    FlagSpec::new("--summary", "summary", FlagKind::Str),
    FlagSpec::new("--category", "category", FlagKind::Str),
    FlagSpec::new("--error-code", "error_code", FlagKind::Str),
    FlagSpec::new("--latency-ms", "latency_ms", FlagKind::U64),
    FlagSpec::new("--retries", "retry_count", FlagKind::U32),
    FlagSpec::new("--list", "list_only", FlagKind::ConstBool(true)),
];

#[inline(never)]
fn split_flag_and_pos(args: &[String]) -> (Vec<String>, Vec<String>) {
    let mut flags = Vec::with_capacity(args.len());
    let mut pos = Vec::new();
    let mut cur = Cursor::new(args);
    while let Some(tok) = cur.next_token() {
        if tok.starts_with("--") {
            let (f, v) = split_flag(tok);
            flags.push(tok.to_string());
            let is_bool_only = matches!(f, "--offline" | "--consent" | "--list");
            if v.is_none()
                && !is_bool_only
                && let Some(val) = cur.next_token()
            {
                flags.push(val.to_string());
            }
        } else {
            pos.push(tok.to_string());
        }
    }
    (flags, pos)
}

fn take_opt_str(map: &mut serde_json::Map<String, Value>, k: &str) -> Option<String> {
    map.remove(k).and_then(|v| v.as_str().map(str::to_string))
}

fn take_bool(map: &mut serde_json::Map<String, Value>, k: &str) -> bool {
    map.remove(k).and_then(|v| v.as_bool()).unwrap_or(false)
}

#[inline(never)]
pub(crate) fn parse_feedback_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'feedback' (expected: preview|bundle|friction|crash)",
        ));
    };
    match sub.as_str() {
        "preview" => {
            let (flag_args, pos) = split_flag_and_pos(rest);
            let mut val = parse_table_value(&flag_args, PREVIEW_SPECS, TableOpts::EMPTY)?;
            let map = val.as_object_mut().unwrap();
            let summary = resolve_summary(take_opt_str(map, "summary"), &pos, "feedback preview")?;
            let repro_steps = map
                .remove("repro_steps")
                .and_then(|v| v.as_array().cloned())
                .map(|arr| {
                    arr.into_iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            Ok(Commands::Feedback {
                action: Box::new(FeedbackCommands::Preview {
                    summary,
                    kind: take_opt_str(map, "kind").unwrap_or_else(|| "bug".to_string()),
                    repro_steps,
                    error_code: take_opt_str(map, "error_code"),
                    contact: take_opt_str(map, "contact"),
                    offline: take_bool(map, "offline"),
                }),
            })
        }
        "bundle" => {
            let (flag_args, pos) = split_flag_and_pos(rest);
            let mut val = parse_table_value(&flag_args, BUNDLE_SPECS, TableOpts::EMPTY)?;
            let map = val.as_object_mut().unwrap();
            let summary = resolve_summary(take_opt_str(map, "summary"), &pos, "feedback bundle")?;
            Ok(Commands::Feedback {
                action: Box::new(FeedbackCommands::Bundle {
                    summary,
                    kind: take_opt_str(map, "kind").unwrap_or_else(|| "bug".to_string()),
                    channel: take_opt_str(map, "channel")
                        .unwrap_or_else(|| "local-bundle".to_string()),
                    out_dir: take_opt_str(map, "out_dir"),
                    relay_url: take_opt_str(map, "relay_url"),
                    consent: take_bool(map, "consent"),
                    offline: take_bool(map, "offline"),
                }),
            })
        }
        "friction" => {
            let (flag_args, pos) = split_flag_and_pos(rest);
            let mut val = parse_table_value(
                &flag_args,
                FRICTION_SPECS,
                TableOpts {
                    default_actor: true,
                    ..TableOpts::EMPTY
                },
            )?;
            let map = val.as_object_mut().unwrap();
            let list = map
                .get("list_only")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !list && !map.contains_key("summary") {
                if !pos.is_empty() {
                    map.insert("summary".to_string(), Value::String(pos.join(" ")));
                } else {
                    return Err(CliParseError::err(
                        "error: 'feedback friction' requires --summary <TEXT> or --list",
                    ));
                }
            }
            map.entry("tool_or_cmd".to_string())
                .or_insert_with(|| Value::String("flxctl".to_string()));
            map.entry("summary".to_string())
                .or_insert_with(|| Value::String(String::new()));
            map.entry("category".to_string())
                .or_insert_with(|| Value::String("other".to_string()));
            map.entry("retry_count".to_string())
                .or_insert_with(|| Value::from(0u32));
            map.entry("list_only".to_string())
                .or_insert_with(|| Value::Bool(false));
            Ok(Commands::Rpc {
                method: "feedback.report_friction",
                params: val,
            })
        }
        "crash" => {
            let mut dismiss = false;
            for tok in rest {
                if tok == "--dismiss" {
                    dismiss = true;
                } else {
                    return Err(unexpected_flag(tok));
                }
            }
            Ok(Commands::Rpc {
                method: if dismiss {
                    "feedback.crash_dismiss"
                } else {
                    "feedback.crash_pending"
                },
                params: json!({ "actor_kind": "human", "actor_id": "cli" }),
            })
        }
        _ => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'feedback {sub}'"
        ))),
    }
}

fn resolve_summary(
    explicit: Option<String>,
    pos: &[String],
    cmd: &str,
) -> Result<String, CliParseError> {
    match explicit {
        Some(s) => {
            no_extra_pos(pos)?;
            Ok(s)
        }
        None if !pos.is_empty() => Ok(pos.join(" ")),
        None => Err(CliParseError::err(format!(
            "error: missing required --summary <TEXT> for '{cmd}'"
        ))),
    }
}
