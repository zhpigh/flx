//! Compact CLI parser for Wave 84A capture observability, rewrite/mock, replay, and HAR export.

use std::fs;

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, split_flag, unexpected_flag};
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table};

const WATERFALL_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--limit", "limit", FlagKind::U64),
    FlagSpec::new("--offset", "offset", FlagKind::U64),
    FlagSpec::new("--host", "host", FlagKind::Str),
    FlagSpec::new("--method", "method", FlagKind::Str),
    FlagSpec::new("--status", "status", FlagKind::U16),
    FlagSpec::new(
        "--only-rewritten",
        "only_rewritten",
        FlagKind::ConstBool(true),
    ),
    FlagSpec::new(
        "--only-bypassed",
        "only_bypassed",
        FlagKind::ConstBool(true),
    ),
];

const REPLAY_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--entry-id", "entry_id", FlagKind::Str),
    FlagSpec::new("--id", "entry_id", FlagKind::Str),
    FlagSpec::new("--timeout-ms", "timeout_ms", FlagKind::U64),
    FlagSpec::new("--reason", "reason", FlagKind::Str),
];

const HAR_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--limit", "limit", FlagKind::U64),
    FlagSpec::new("--host", "host", FlagKind::Str),
    FlagSpec::new("--entry-id", "entry_ids", FlagKind::StrList),
    FlagSpec::new("--id", "entry_ids", FlagKind::StrList),
];

#[inline(never)]
pub(crate) fn parse_capture_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'capture' (waterfall, rewrite, replay, export-har)",
        ));
    };
    match sub.as_str() {
        "waterfall" => {
            parse_rpc_table("capture.waterfall", rest, WATERFALL_SPECS, TableOpts::EMPTY)
        }
        "rewrite" => parse_rewrite(rest),
        "replay" => parse_rpc_table(
            "capture.replay",
            rest,
            REPLAY_SPECS,
            TableOpts {
                pos_key: Some("entry_id"),
                req_pos: true,
                ..TableOpts::EMPTY
            },
        ),
        "export-har" => parse_rpc_table("capture.export_har", rest, HAR_SPECS, TableOpts::EMPTY),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'capture {other}'"
        ))),
    }
}

fn parse_rewrite(rest: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, tail)) = rest.split_first() else {
        return Ok(Commands::Rpc {
            method: "capture.rewrite_list",
            params: flx_core::json_empty_obj(),
        });
    };
    match sub.as_str() {
        "list" => parse_empty_rpc("capture.rewrite_list", tail),
        "set" => parse_rewrite_set(tail),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'capture rewrite {other}' (expected list or set)"
        ))),
    }
}

fn parse_rewrite_set(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pairs: Vec<(&str, Value)> = vec![
        ("actor_kind", Value::String("human".to_string())),
        ("actor_id", Value::String("cli".to_string())),
    ];
    let mut bypass: Vec<Value> = Vec::new();

    while let Some(tok) = cur.next_token() {
        let (f, v) = split_flag(tok);
        match f {
            "--rules-json" => {
                let raw = cur.take_val(f, v)?;
                let parsed: Value = flx_core::parse_strict_json_str(&raw)
                    .map_err(|e| CliParseError::err(format!("error: invalid --rules-json: {e}")))?;
                pairs.push(("rules", parsed));
            }
            "--rules-file" => {
                let path = cur.take_val(f, v)?;
                let raw = fs::read_to_string(&path).map_err(|e| {
                    CliParseError::err(format!("error: failed to read --rules-file '{path}': {e}"))
                })?;
                let parsed: Value = flx_core::parse_strict_json_str(&raw).map_err(|e| {
                    CliParseError::err(format!("error: invalid JSON in '{path}': {e}"))
                })?;
                pairs.push(("rules", parsed));
            }
            "--clear" => pairs.push(("rules", Value::Array(Vec::new()))),
            "--capture-enabled" => {
                pairs.push(("capture_enabled", Value::Bool(cur.take_bool(f, v)?)))
            }
            "--https-decrypt" => {
                pairs.push(("https_decrypt_enabled", Value::Bool(cur.take_bool(f, v)?)))
            }
            "--bypass" => bypass.push(Value::String(cur.take_val(f, v)?)),
            "--reason" => pairs.push(("reason", Value::String(cur.take_val(f, v)?))),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if !bypass.is_empty() {
        pairs.push(("custom_bypass_domains", Value::Array(bypass)));
    }
    Ok(Commands::Rpc {
        method: "capture.rewrite_set",
        params: flx_core::json_obj(&mut pairs),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ss(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_capture_waterfall_rewrite_replay_and_export_har() {
        let Commands::Rpc { method, params } = parse_capture_command(&ss(&[
            "waterfall",
            "--limit",
            "20",
            "--host",
            "example.test",
            "--only-rewritten",
        ]))
        .unwrap() else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "capture.waterfall");
        assert_eq!(params["limit"], 20);
        assert_eq!(params["host"], "example.test");
        assert_eq!(params["only_rewritten"], true);

        let Commands::Rpc { method, .. } = parse_capture_command(&ss(&["rewrite"])).unwrap() else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "capture.rewrite_list");

        let Commands::Rpc { method, params } = parse_capture_command(&ss(&[
            "rewrite",
            "set",
            "--clear",
            "--https-decrypt",
            "true",
            "--bypass",
            "corp.example",
        ]))
        .unwrap() else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "capture.rewrite_set");
        assert_eq!(params["https_decrypt_enabled"], true);
        assert_eq!(params["rules"], serde_json::json!([]));

        let Commands::Rpc { method, params } =
            parse_capture_command(&ss(&["replay", "cap-7", "--timeout-ms", "2500"])).unwrap()
        else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "capture.replay");
        assert_eq!(params["entry_id"], "cap-7");
        assert_eq!(params["timeout_ms"], 2500);

        let Commands::Rpc { method, params } =
            parse_capture_command(&ss(&["export-har", "--limit", "50", "--host", "api.test"]))
                .unwrap()
        else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "capture.export_har");
        assert_eq!(params["limit"], 50);
        assert_eq!(params["host"], "api.test");
    }
}
