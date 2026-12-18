//! Compact CLI parser for `flxctl roam [trigger|status]` and `flxctl network roam|status` (Wave 60).

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, split_flag, unexpected_flag};

#[inline(never)]
pub(crate) fn parse_roam_command(args: &[String]) -> Result<Commands, CliParseError> {
    match args.split_first() {
        Some((sub, rest)) if sub == "status" => parse_roam_status(rest),
        Some((sub, rest)) if sub == "trigger" => parse_roam_trigger(rest),
        _ => parse_roam_trigger(args),
    }
}

#[inline(never)]
pub(crate) fn parse_network_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'network' (roam|status)",
        ));
    };
    match sub.as_str() {
        "roam" => parse_roam_trigger(rest),
        "status" | "roam-status" | "roam_status" => parse_roam_status(rest),
        other => Err(unexpected_flag(other)),
    }
}

fn parse_roam_status(args: &[String]) -> Result<Commands, CliParseError> {
    if let Some(tok) = args.first() {
        return Err(unexpected_flag(tok));
    }
    Ok(Commands::Roam {
        method: "network.roam_status",
        params: flx_core::json_empty_obj(),
    })
}

fn parse_roam_trigger(args: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(args);
    let mut pairs: Vec<(&'static str, Value)> = Vec::new();
    let mut has_actor = false;
    let mut has_actor_id = false;
    while let Some(tok) = cur.next_token() {
        let (f, v) = split_flag(tok);
        match f {
            "--reason" => pairs.push(("reason", Value::String(cur.take_val(f, v)?))),
            "--circle" | "--circle-id" => {
                pairs.push(("circle_id", Value::String(cur.take_val(f, v)?)));
            }
            "--close-stale-conns" => {
                pairs.push(("close_stale_conns", Value::Bool(cur.take_bool(f, v)?)));
            }
            "--no-close-stale-conns" => {
                pairs.push(("close_stale_conns", Value::Bool(false)));
            }
            "--probe-timeout-ms" => {
                pairs.push(("probe_timeout_ms", Value::from(cur.take_num::<u64>(f, v)?)));
            }
            "--actor" => {
                has_actor = true;
                pairs.push(("actor_kind", Value::String(cur.take_val(f, v)?)));
            }
            "--actor-id" => {
                has_actor_id = true;
                pairs.push(("actor_id", Value::String(cur.take_val(f, v)?)));
            }
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if !has_actor {
        pairs.push(("actor_kind", Value::String("human".to_string())));
    }
    if !has_actor_id {
        pairs.push(("actor_id", Value::String("cli".to_string())));
    }
    Ok(Commands::Roam {
        method: "network.roam",
        params: flx_core::json_obj(&mut pairs),
    })
}
