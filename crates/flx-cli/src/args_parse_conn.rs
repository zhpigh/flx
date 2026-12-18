//! Compact CLI parser for `flxctl conn list|close|close-all|stats` (Wave 60).

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

#[inline(never)]
pub(crate) fn parse_conn_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'conn' (list|close|close-all|stats)",
        ));
    };
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut pairs: Vec<(&'static str, Value)> = Vec::new();

    match sub.as_str() {
        "list" => {
            while let Some(tok) = cur.next_token() {
                let (f, v) = split_flag(tok);
                match f {
                    "--state" => pairs.push(("state", Value::String(cur.take_val(f, v)?))),
                    "--outbound" => pairs.push(("outbound", Value::String(cur.take_val(f, v)?))),
                    "--circle" | "--circle-id" => {
                        pairs.push(("circle_id", Value::String(cur.take_val(f, v)?)));
                    }
                    "--rule-type" => {
                        pairs.push(("rule_type", Value::String(cur.take_val(f, v)?)));
                    }
                    "--query" => pairs.push(("query", Value::String(cur.take_val(f, v)?))),
                    "--limit" => pairs.push(("limit", Value::from(cur.take_num::<u64>(f, v)?))),
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            let params = if pairs.is_empty() {
                flx_core::json_empty_obj()
            } else {
                flx_core::json_obj(&mut pairs)
            };
            Ok(Commands::Conn {
                method: "conn.list",
                params,
            })
        }
        "close" => {
            let mut has_id = false;
            let mut has_actor = false;
            let mut has_actor_id = false;
            while let Some(tok) = cur.next_token() {
                if !tok.starts_with("--") {
                    pos.push(tok.to_string());
                    continue;
                }
                let (f, v) = split_flag(tok);
                match f {
                    "--id" | "--conn-id" => {
                        has_id = true;
                        pairs.push(("id", Value::String(cur.take_val(f, v)?)));
                    }
                    "--reason" => pairs.push(("reason", Value::String(cur.take_val(f, v)?))),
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
            if !has_id {
                if !pos.is_empty() {
                    pairs.push(("id", Value::String(pos.remove(0))));
                } else {
                    return Err(CliParseError::err("error: missing required --id <id>"));
                }
            }
            no_extra_pos(&pos)?;
            if !has_actor {
                pairs.push(("actor_kind", Value::String("human".to_string())));
            }
            if !has_actor_id {
                pairs.push(("actor_id", Value::String("cli".to_string())));
            }
            Ok(Commands::Conn {
                method: "conn.close",
                params: flx_core::json_obj(&mut pairs),
            })
        }
        "close-all" | "close_all" => {
            let mut has_actor = false;
            let mut has_actor_id = false;
            while let Some(tok) = cur.next_token() {
                let (f, v) = split_flag(tok);
                match f {
                    "--outbound" => pairs.push(("outbound", Value::String(cur.take_val(f, v)?))),
                    "--circle" | "--circle-id" => {
                        pairs.push(("circle_id", Value::String(cur.take_val(f, v)?)));
                    }
                    "--rule-type" => {
                        pairs.push(("rule_type", Value::String(cur.take_val(f, v)?)));
                    }
                    "--reason" => pairs.push(("reason", Value::String(cur.take_val(f, v)?))),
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
            Ok(Commands::Conn {
                method: "conn.close_all",
                params: flx_core::json_obj(&mut pairs),
            })
        }
        "stats" => {
            if let Some(tok) = cur.next_token() {
                return Err(unexpected_flag(tok));
            }
            Ok(Commands::Conn {
                method: "conn.stats",
                params: flx_core::json_empty_obj(),
            })
        }
        other => Err(unexpected_flag(other)),
    }
}
