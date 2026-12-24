//! V1 Mesh (`stealth`, `device-update`, `subnet`, `relay`, `pair-code`) and `mcp [serve]` CLI parsers.

use crate::args::{CliParseError, Commands, McpArgs};
use crate::args_parse::{Cursor, no_extra_pos, req_pos, split_flag, unexpected_flag};
use crate::args_parse_v1::parse_on_off;
use crate::args_table::{
    DefaultVal, FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table,
    parse_rpc_table_defaults,
};

#[inline(never)]
pub(crate) fn parse_mesh_v1_subcommand(
    sub: &str,
    rest: &[String],
) -> Result<Commands, CliParseError> {
    match sub {
        "stealth" => {
            let mut pos: Vec<String> = rest.to_vec();
            let mode = req_pos(&mut pos, "on|off")?;
            no_extra_pos(&pos)?;
            let shields_up = parse_on_off(&mode, "stealth")?;
            Ok(Commands::Rpc {
                method: "mesh.device_update",
                params: flx_core::cjson!({
                    "id": "self",
                    "shields_up": shields_up,
                    "actor_kind": "human",
                    "actor_id": "cli"
                }),
            })
        }
        "device-update" => parse_rpc_table_defaults(
            "mesh.device_update",
            rest,
            &[
                FlagSpec::new("--id", "id", FlagKind::Str),
                FlagSpec::new("--name", "name", FlagKind::Str),
                FlagSpec::new("--shields-up", "shields_up", FlagKind::Bool),
                FlagSpec::new("--allow-exit-node", "allow_exit_node", FlagKind::Bool),
                FlagSpec::new("--share-local-subnet", "share_local_subnet", FlagKind::Bool),
                FlagSpec::new("--circle", "circles", FlagKind::StrList),
                FlagSpec::new("--subnet", "subnet_cidrs", FlagKind::StrList),
            ],
            TableOpts {
                pos_key: None,
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
            &[("id", DefaultVal::Str("self"))],
        ),
        "subnet" => parse_mesh_subnet(rest),
        "relay" => parse_mesh_relay(rest),
        "pair-code" => parse_rpc_table_defaults(
            "pair.create",
            rest,
            &[
                FlagSpec::new("--relay", "relay", FlagKind::Str),
                FlagSpec::new("--ttl-secs", "ttl_secs", FlagKind::U64),
            ],
            TableOpts::EMPTY,
            &[("ttl_secs", DefaultVal::U64(300))],
        ),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'mesh {other}'"
        ))),
    }
}

fn parse_mesh_subnet(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'mesh subnet' (list|set|approve)",
        ));
    };
    match sub.as_str() {
        "list" => parse_empty_rpc("mesh.subnet_list", rest),
        "set" => parse_rpc_table(
            "mesh.subnet_set",
            rest,
            &[
                FlagSpec::new("--cidr", "cidr", FlagKind::Str),
                FlagSpec::new("--cidrs", "cidrs", FlagKind::StrList),
                FlagSpec::new("--peer", "peer_id", FlagKind::Str),
                FlagSpec::new("--action", "action", FlagKind::Str),
                FlagSpec::new("--share-local-subnet", "share_local_subnet", FlagKind::Bool),
            ],
            TableOpts {
                pos_key: Some("cidr"),
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "approve" => parse_rpc_table(
            "mesh.subnet_approve",
            rest,
            &[
                FlagSpec::new("--cidr", "cidr", FlagKind::Str),
                FlagSpec::new("--peer", "peer_id", FlagKind::Str),
            ],
            TableOpts {
                pos_key: Some("cidr"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'mesh subnet {other}'"
        ))),
    }
}

fn parse_mesh_relay(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'mesh relay' (list|set)",
        ));
    };
    match sub.as_str() {
        "list" => parse_empty_rpc("mesh.relay_list", rest),
        "set" => parse_rpc_table(
            "mesh.relay_set",
            rest,
            &[
                FlagSpec::new("--url", "url", FlagKind::Str),
                FlagSpec::new("--addr", "url", FlagKind::Str),
                FlagSpec::new("--region", "region", FlagKind::Str),
                FlagSpec::new("--clear", "clear", FlagKind::BoolOptTrue),
            ],
            TableOpts {
                pos_key: Some("url"),
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'mesh relay {other}'"
        ))),
    }
}

#[inline(never)]
pub(crate) fn parse_mcp_command(args: &[String]) -> Result<Commands, CliParseError> {
    let slice = match args.first().map(String::as_str) {
        Some("serve") => &args[1..],
        _ => args,
    };
    let mut cfg = McpArgs::default();
    let mut cur = Cursor::new(slice);
    while let Some(tok) = cur.next_token() {
        match split_flag(tok) {
            ("--confirm-ms", v) => cfg.confirm_ms = cur.take_num("--confirm-ms", v)?,
            ("--stdio", None) => cfg.http_listen = None,
            ("--http", v) => {
                let addr = match v {
                    Some(a) => a.to_string(),
                    None => cur.take_val("--http", None)?,
                };
                cfg.http_listen = Some(addr);
            }
            ("--allow-lan-circle", v) => {
                cfg.allow_lan_circles
                    .push(cur.take_val("--allow-lan-circle", v)?);
            }
            ("--allow-cidr", v) => cfg.allow_cidrs.push(cur.take_val("--allow-cidr", v)?),
            ("--allow-loopback", v) => cfg.allow_loopback = cur.take_bool("--allow-loopback", v)?,
            ("--disable-tool", v) => cfg.disable_tools.push(cur.take_val("--disable-tool", v)?),
            ("--enable-tool", v) => cfg.enable_tools.push(cur.take_val("--enable-tool", v)?),
            ("--global-perm", v) => cfg.global_perm = Some(cur.take_val("--global-perm", v)?),
            ("--strict-acl", None) => cfg.strict_acl = true,
            ("--timeout-sec", v) => cfg.timeout_sec = cur.take_num("--timeout-sec", v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    Ok(Commands::Mcp(Box::new(cfg)))
}
