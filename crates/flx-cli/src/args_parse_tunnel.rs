//! Compact CLI parser for `flxctl tunnel open|close|list` (Wave 55 `flx-link-core`).

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

#[inline(never)]
pub(crate) fn parse_tunnel_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'tunnel' (open|close|list)",
        ));
    };
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut pairs: Vec<(&'static str, Value)> = Vec::new();

    match sub.as_str() {
        "open" => {
            let mut has_target = false;
            let mut has_actor = false;
            let mut has_actor_id = false;
            let mut via_hops: Vec<Value> = Vec::new();
            while let Some(tok) = cur.next_token() {
                if !tok.starts_with("--") {
                    pos.push(tok.to_string());
                    continue;
                }
                let (f, v) = split_flag(tok);
                match f {
                    "--target" => {
                        has_target = true;
                        pairs.push(("target", Value::String(cur.take_val(f, v)?)));
                    }
                    "--ttl" | "--ttl-secs" => {
                        pairs.push(("ttl_secs", Value::from(cur.take_num::<u64>(f, v)?)));
                    }
                    "--via" => {
                        pairs.push(("via", Value::String(cur.take_val(f, v)?)));
                    }
                    "--qos" | "--qos-class" => {
                        pairs.push(("qos_class", Value::String(cur.take_val(f, v)?)));
                    }
                    "--keepalive-secs" => {
                        pairs.push(("keepalive_secs", Value::from(cur.take_num::<u64>(f, v)?)));
                    }
                    "--max-idle-secs" => {
                        pairs.push(("max_idle_secs", Value::from(cur.take_num::<u64>(f, v)?)));
                    }
                    "--reuse-key" => {
                        pairs.push(("reuse_key", Value::String(cur.take_val(f, v)?)));
                    }
                    "--via-hop" => {
                        via_hops.push(Value::String(cur.take_val(f, v)?));
                    }
                    "--app" | "--owner-app" => {
                        pairs.push(("owner_app", Value::String(cur.take_val(f, v)?)));
                    }
                    "--reason" => {
                        pairs.push(("reason", Value::String(cur.take_val(f, v)?)));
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
            if !has_target {
                if !pos.is_empty() {
                    pairs.push(("target", Value::String(pos.remove(0))));
                } else {
                    return Err(CliParseError::err(
                        "error: missing required --target <host:port>",
                    ));
                }
            }
            no_extra_pos(&pos)?;
            if !via_hops.is_empty() {
                pairs.push(("via_hops", Value::Array(via_hops)));
            }
            if !has_actor {
                pairs.push(("actor_kind", Value::String("human".to_string())));
            }
            if !has_actor_id {
                pairs.push(("actor_id", Value::String("cli".to_string())));
            }
            Ok(Commands::Tunnel {
                method: "tunnel.open",
                params: flx_core::json_obj(&mut pairs),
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
                    "--id" | "--tunnel-id" => {
                        has_id = true;
                        pairs.push(("tunnel_id", Value::String(cur.take_val(f, v)?)));
                    }
                    "--reason" => {
                        pairs.push(("reason", Value::String(cur.take_val(f, v)?)));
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
            if !has_id {
                if !pos.is_empty() {
                    pairs.push(("tunnel_id", Value::String(pos.remove(0))));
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
            Ok(Commands::Tunnel {
                method: "tunnel.close",
                params: flx_core::json_obj(&mut pairs),
            })
        }
        "list" => {
            while let Some(tok) = cur.next_token() {
                let (f, v) = split_flag(tok);
                match f {
                    "--app" | "--owner-app" => {
                        pairs.push(("owner_app", Value::String(cur.take_val(f, v)?)));
                    }
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            let params = if pairs.is_empty() {
                flx_core::json_empty_obj()
            } else {
                flx_core::json_obj(&mut pairs)
            };
            Ok(Commands::Tunnel {
                method: "tunnel.list",
                params,
            })
        }
        other => Err(unexpected_flag(other)),
    }
}
