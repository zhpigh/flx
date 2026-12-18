//! Compact CLI parsers for Wave 74:
//! - `flxctl sub-schedule set|status|tick`
//! - `flxctl failover status|evaluate`

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

#[inline(never)]
pub(crate) fn parse_sub_schedule_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'sub-schedule' (set|status|tick)",
        ));
    };
    match sub.as_str() {
        "set" => parse_sub_schedule_set(rest),
        "status" => parse_sub_schedule_status(rest),
        "tick" => parse_sub_schedule_tick(rest),
        other => Err(unexpected_flag(other)),
    }
}

#[inline(never)]
pub(crate) fn parse_failover_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'failover' (status|evaluate)",
        ));
    };
    match sub.as_str() {
        "status" => parse_failover_status(rest),
        "evaluate" => parse_failover_evaluate(rest),
        other => Err(unexpected_flag(other)),
    }
}

fn parse_sub_schedule_set(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut sub_id, mut enabled, mut interval_secs) = (None, None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--sub-id" | "--id" => sub_id = Some(cur.take_val(f, v)?),
            "--enabled" => enabled = Some(cur.take_bool(f, v)?),
            "--interval-secs" | "--interval" => interval_secs = Some(cur.take_num::<u64>(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let sub_id = sub_id
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required --sub-id <sub_id>"))?;
    no_extra_pos(&pos)?;
    let mut pairs: Vec<(&str, Value)> = vec![
        ("sub_id", Value::String(sub_id)),
        ("actor_kind", Value::String(actor)),
        ("actor_id", Value::String(actor_id)),
    ];
    if let Some(en) = enabled {
        pairs.push(("enabled", Value::Bool(en)));
    }
    if let Some(iv) = interval_secs {
        pairs.push(("interval_secs", Value::from(iv)));
    }
    Ok(Commands::SubSchedule {
        method: "sub.schedule_set",
        params: flx_core::json_obj(&mut pairs),
    })
}

fn parse_sub_schedule_status(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut sub_id = None;
    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--sub-id" | "--id" => sub_id = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if sub_id.is_none() && !pos.is_empty() {
        sub_id = Some(pos.remove(0));
    }
    no_extra_pos(&pos)?;
    let params = match sub_id {
        Some(id) => flx_core::json_obj(&mut [("sub_id", Value::String(id))]),
        None => flx_core::json_empty_obj(),
    };
    Ok(Commands::SubSchedule {
        method: "sub.schedule_status",
        params,
    })
}

fn parse_sub_schedule_tick(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut sub_id, mut now_ms, mut force) = (None, None, false);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--sub-id" | "--id" => sub_id = Some(cur.take_val(f, v)?),
            "--now-ms" => now_ms = Some(cur.take_num::<u64>(f, v)?),
            "--force" => {
                force = match v {
                    Some(_) => cur.take_bool(f, v)?,
                    None => true,
                };
            }
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if sub_id.is_none() && !pos.is_empty() {
        sub_id = Some(pos.remove(0));
    }
    no_extra_pos(&pos)?;
    let mut pairs: Vec<(&str, Value)> = vec![
        ("actor_kind", Value::String(actor)),
        ("actor_id", Value::String(actor_id)),
    ];
    if let Some(id) = sub_id {
        pairs.push(("sub_id", Value::String(id)));
    }
    if let Some(now) = now_ms {
        pairs.push(("now_ms", Value::from(now)));
    }
    if force {
        pairs.push(("force", Value::Bool(true)));
    }
    Ok(Commands::SubSchedule {
        method: "sub.schedule_tick",
        params: flx_core::json_obj(&mut pairs),
    })
}

fn parse_failover_status(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut group = None;
    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--group" => group = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if group.is_none() && !pos.is_empty() {
        group = Some(pos.remove(0));
    }
    no_extra_pos(&pos)?;
    let params = match group {
        Some(g) => flx_core::json_obj(&mut [("group", Value::String(g))]),
        None => flx_core::json_empty_obj(),
    };
    Ok(Commands::Failover {
        method: "health.failover_status",
        params,
    })
}

fn parse_failover_evaluate(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut group, mut consecutive_failures, mut now_ms, mut strict_hold) =
        (None, None, None, None);
    let (mut failure_threshold, mut cooldown_ms) = (None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--group" => group = Some(cur.take_val(f, v)?),
            "--consecutive-failures" => consecutive_failures = Some(cur.take_num::<u32>(f, v)?),
            "--now-ms" => now_ms = Some(cur.take_num::<u64>(f, v)?),
            "--strict-hold" => {
                strict_hold = Some(match v {
                    Some(_) => cur.take_bool(f, v)?,
                    None => true,
                });
            }
            "--failure-threshold" => failure_threshold = Some(cur.take_num::<u32>(f, v)?),
            "--cooldown-ms" => cooldown_ms = Some(cur.take_num::<u64>(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if group.is_none() && !pos.is_empty() {
        group = Some(pos.remove(0));
    }
    no_extra_pos(&pos)?;
    let mut pairs: Vec<(&str, Value)> = vec![
        ("actor_kind", Value::String(actor)),
        ("actor_id", Value::String(actor_id)),
    ];
    if let Some(g) = group {
        pairs.push(("group", Value::String(g)));
    }
    if let Some(cf) = consecutive_failures {
        pairs.push(("consecutive_failures", Value::from(cf)));
    }
    if let Some(now) = now_ms {
        pairs.push(("now_ms", Value::from(now)));
    }
    if let Some(sh) = strict_hold {
        pairs.push(("strict_hold", Value::Bool(sh)));
    }
    if let Some(ft) = failure_threshold {
        pairs.push(("failure_threshold", Value::from(ft)));
    }
    if let Some(cd) = cooldown_ms {
        pairs.push(("cooldown_ms", Value::from(cd)));
    }
    Ok(Commands::Failover {
        method: "health.evaluate_failover",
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
    fn parses_sub_schedule_and_failover_cli_commands() {
        let Commands::SubSchedule { method, params } = parse_sub_schedule_command(&ss(&[
            "set",
            "my-sub",
            "--enabled",
            "true",
            "--interval-secs",
            "3600",
        ]))
        .unwrap() else {
            panic!("expected SubSchedule");
        };
        assert_eq!(method, "sub.schedule_set");
        assert_eq!(params["sub_id"], "my-sub");
        assert_eq!(params["enabled"], true);
        assert_eq!(params["interval_secs"], 3600);

        let Commands::SubSchedule { method, params } = parse_sub_schedule_command(&ss(&[
            "tick", "--sub-id", "my-sub", "--now-ms", "9999", "--force",
        ]))
        .unwrap() else {
            panic!("expected SubSchedule");
        };
        assert_eq!(method, "sub.schedule_tick");
        assert_eq!(params["force"], true);
        assert_eq!(params["now_ms"], 9999);

        let Commands::Failover { method, params } = parse_failover_command(&ss(&[
            "evaluate",
            "pool-hk",
            "--consecutive-failures",
            "3",
            "--strict-hold",
        ]))
        .unwrap() else {
            panic!("expected Failover");
        };
        assert_eq!(method, "health.evaluate_failover");
        assert_eq!(params["group"], "pool-hk");
        assert_eq!(params["consecutive_failures"], 3);
        assert_eq!(params["strict_hold"], true);
    }
}
