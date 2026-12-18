//! Compact CLI parser for Wave 84A capture observability, rewrite/mock, replay, and HAR export:
//! - `flxctl capture waterfall [--limit <n>] [--offset <n>] [--host <h>] [--method <m>] [--status <code>] [--only-rewritten] [--only-bypassed]`
//! - `flxctl capture rewrite [list | set (--rules-json <json> | --rules-file <path> | --clear) [--capture-enabled <bool>] [--https-decrypt <bool>] [--bypass <domain>]... [--reason <r>]]`
//! - `flxctl capture replay <entry_id> [--timeout-ms <ms>] [--reason <r>]`
//! - `flxctl capture export-har [--limit <n>] [--host <h>] [--entry-id <id>]...`

use std::fs;

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

#[inline(never)]
pub(crate) fn parse_capture_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'capture' (waterfall, rewrite, replay, export-har)",
        ));
    };
    match sub.as_str() {
        "waterfall" => parse_waterfall(rest),
        "rewrite" => parse_rewrite(rest),
        "replay" => parse_replay(rest),
        "export-har" => parse_export_har(rest),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'capture {other}'"
        ))),
    }
}

fn parse_waterfall(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pairs: Vec<(&str, Value)> = Vec::new();
    while let Some(tok) = cur.next_token() {
        let (f, v) = split_flag(tok);
        match f {
            "--limit" => pairs.push(("limit", Value::from(cur.take_num::<u64>(f, v)?))),
            "--offset" => pairs.push(("offset", Value::from(cur.take_num::<u64>(f, v)?))),
            "--host" => pairs.push(("host", Value::String(cur.take_val(f, v)?))),
            "--method" => pairs.push(("method", Value::String(cur.take_val(f, v)?))),
            "--status" => pairs.push(("status", Value::from(cur.take_num::<u16>(f, v)?))),
            "--only-rewritten" => pairs.push(("only_rewritten", Value::Bool(true))),
            "--only-bypassed" => pairs.push(("only_bypassed", Value::Bool(true))),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    Ok(Commands::Capture {
        method: "capture.waterfall",
        params: flx_core::json_obj(&mut pairs),
    })
}

fn parse_rewrite(rest: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, tail)) = rest.split_first() else {
        return Ok(Commands::Capture {
            method: "capture.rewrite_list",
            params: flx_core::json_empty_obj(),
        });
    };
    match sub.as_str() {
        "list" => {
            if let Some(tok) = tail.first() {
                return Err(unexpected_flag(tok));
            }
            Ok(Commands::Capture {
                method: "capture.rewrite_list",
                params: flx_core::json_empty_obj(),
            })
        }
        "set" => parse_rewrite_set(tail),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'capture rewrite {other}' (expected list or set)"
        ))),
    }
}

fn parse_rewrite_set(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut rules_val: Option<Value> = None;
    let mut capture_enabled: Option<bool> = None;
    let mut https_decrypt: Option<bool> = None;
    let mut bypass: Vec<Value> = Vec::new();
    let mut reason: Option<String> = None;

    while let Some(tok) = cur.next_token() {
        let (f, v) = split_flag(tok);
        match f {
            "--rules-json" => {
                let raw = cur.take_val(f, v)?;
                let parsed: Value = flx_core::parse_strict_json_str(&raw)
                    .map_err(|e| CliParseError::err(format!("error: invalid --rules-json: {e}")))?;
                rules_val = Some(parsed);
            }
            "--rules-file" => {
                let path = cur.take_val(f, v)?;
                let raw = fs::read_to_string(&path).map_err(|e| {
                    CliParseError::err(format!("error: failed to read --rules-file '{path}': {e}"))
                })?;
                let parsed: Value = flx_core::parse_strict_json_str(&raw).map_err(|e| {
                    CliParseError::err(format!("error: invalid JSON in '{path}': {e}"))
                })?;
                rules_val = Some(parsed);
            }
            "--clear" => rules_val = Some(Value::Array(Vec::new())),
            "--capture-enabled" => capture_enabled = Some(cur.take_bool(f, v)?),
            "--https-decrypt" => https_decrypt = Some(cur.take_bool(f, v)?),
            "--bypass" => bypass.push(Value::String(cur.take_val(f, v)?)),
            "--reason" => reason = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }

    let mut pairs: Vec<(&str, Value)> = vec![
        ("actor_kind", Value::String("human".to_string())),
        ("actor_id", Value::String("cli".to_string())),
    ];
    if let Some(rv) = rules_val {
        pairs.push(("rules", rv));
    }
    if let Some(en) = capture_enabled {
        pairs.push(("capture_enabled", Value::Bool(en)));
    }
    if let Some(dec) = https_decrypt {
        pairs.push(("https_decrypt_enabled", Value::Bool(dec)));
    }
    if !bypass.is_empty() {
        pairs.push(("custom_bypass_domains", Value::Array(bypass)));
    }
    if let Some(r) = reason {
        pairs.push(("reason", Value::String(r)));
    }
    Ok(Commands::Capture {
        method: "capture.rewrite_set",
        params: flx_core::json_obj(&mut pairs),
    })
}

fn parse_replay(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut entry_id, mut timeout_ms, mut reason) = (None, None, None);
    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--entry-id" | "--id" => entry_id = Some(cur.take_val(f, v)?),
            "--timeout-ms" => timeout_ms = Some(cur.take_num::<u64>(f, v)?),
            "--reason" => reason = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let id = entry_id
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required <entry_id>"))?;
    no_extra_pos(&pos)?;
    let mut pairs: Vec<(&str, Value)> = vec![("entry_id", Value::String(id))];
    if let Some(t) = timeout_ms {
        pairs.push(("timeout_ms", Value::from(t)));
    }
    if let Some(r) = reason {
        pairs.push(("reason", Value::String(r)));
    }
    Ok(Commands::Capture {
        method: "capture.replay",
        params: flx_core::json_obj(&mut pairs),
    })
}

fn parse_export_har(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut limit: Option<u64> = None;
    let mut host: Option<String> = None;
    let mut ids: Vec<Value> = Vec::new();
    while let Some(tok) = cur.next_token() {
        let (f, v) = split_flag(tok);
        match f {
            "--limit" => limit = Some(cur.take_num::<u64>(f, v)?),
            "--host" => host = Some(cur.take_val(f, v)?),
            "--entry-id" | "--id" => ids.push(Value::String(cur.take_val(f, v)?)),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let mut pairs: Vec<(&str, Value)> = Vec::new();
    if let Some(l) = limit {
        pairs.push(("limit", Value::from(l)));
    }
    if let Some(h) = host {
        pairs.push(("host", Value::String(h)));
    }
    if !ids.is_empty() {
        pairs.push(("entry_ids", Value::Array(ids)));
    }
    Ok(Commands::Capture {
        method: "capture.export_har",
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
        let Commands::Capture { method, params } = parse_capture_command(&ss(&[
            "waterfall",
            "--limit",
            "20",
            "--host",
            "example.test",
            "--only-rewritten",
        ]))
        .unwrap() else {
            panic!("expected Capture");
        };
        assert_eq!(method, "capture.waterfall");
        assert_eq!(params["limit"], 20);
        assert_eq!(params["host"], "example.test");
        assert_eq!(params["only_rewritten"], true);

        let Commands::Capture { method, .. } = parse_capture_command(&ss(&["rewrite"])).unwrap()
        else {
            panic!("expected Capture");
        };
        assert_eq!(method, "capture.rewrite_list");

        let Commands::Capture { method, params } = parse_capture_command(&ss(&[
            "rewrite",
            "set",
            "--clear",
            "--https-decrypt",
            "true",
            "--bypass",
            "corp.example",
        ]))
        .unwrap() else {
            panic!("expected Capture");
        };
        assert_eq!(method, "capture.rewrite_set");
        assert_eq!(params["https_decrypt_enabled"], true);
        assert_eq!(params["rules"], serde_json::json!([]));

        let Commands::Capture { method, params } =
            parse_capture_command(&ss(&["replay", "cap-7", "--timeout-ms", "2500"])).unwrap()
        else {
            panic!("expected Capture");
        };
        assert_eq!(method, "capture.replay");
        assert_eq!(params["entry_id"], "cap-7");
        assert_eq!(params["timeout_ms"], 2500);

        let Commands::Capture { method, params } =
            parse_capture_command(&ss(&["export-har", "--limit", "50", "--host", "api.test"]))
                .unwrap()
        else {
            panic!("expected Capture");
        };
        assert_eq!(method, "capture.export_har");
        assert_eq!(params["limit"], 50);
        assert_eq!(params["host"], "api.test");
    }
}
