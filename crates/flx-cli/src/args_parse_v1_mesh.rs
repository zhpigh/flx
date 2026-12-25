//! V1 Mesh (`stealth`, `device-update`, `subnet`, `relay`, `pair-code`) and `mcp [serve]` CLI parsers.

use crate::args::{CliParseError, Commands, McpArgs, ZeroVpsPeerArgs};
use crate::args_parse::{Cursor, no_extra_pos, req_pos, split_flag, unexpected_flag};
use crate::args_parse_v1::parse_on_off;
use crate::args_table::{
    DefaultVal, TableOpts, parse_empty_rpc, parse_rpc_table, parse_rpc_table_defaults,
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
            "--id:s,--name:s,--shields-up:b,--allow-exit-node:b,--share-local-subnet:b,--circle=circles:L,--subnet=subnet_cidrs:L",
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
            "--relay:s,--ttl-secs:u",
            TableOpts::EMPTY,
            &[("ttl_secs", DefaultVal::U64(300))],
        ),
        "transport-status" => parse_empty_rpc("mesh.transport_status", rest),
        "ping" => parse_rpc_table_defaults(
            "mesh.ping",
            rest,
            "-c=count:u,--count:u,--timeout-ms:u,--interval-ms:u,--wait-peer-ms:u,--circle-secret:s,--node-id:s,--virtual-ip:s,--relay=relay_url:s,--failover-ms=failover_timeout_ms:u,--no-stun=disable_stun:T",
            TableOpts {
                pos_key: Some("target"),
                req_pos: true,
                req_keys: &[],
                default_actor: false,
            },
            &[("count", DefaultVal::U64(4))],
        ),
        "zero-vps-start" => parse_rpc_table(
            "mesh.zero_vps_start",
            rest,
            "--circle-secret:s,--node-id:s,--virtual-ip:s,--relay=relay_url:s,--failover-ms=failover_timeout_ms:u,--no-stun=disable_stun:T,--no-ipv6=enable_ipv6:F",
            TableOpts {
                pos_key: None,
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "zero-vps-stop" => parse_rpc_table(
            "mesh.zero_vps_stop",
            rest,
            "",
            TableOpts {
                pos_key: None,
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "zero-vps-peer" => parse_zero_vps_peer(rest),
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
            "--cidr:s,--cidrs:L,--peer=peer_id:s,--action:s,--share-local-subnet:b",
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
            "--cidr:s,--peer=peer_id:s",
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
            "--url:s,--addr=url:s,--region:s,--clear:B",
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

fn parse_zero_vps_peer(args: &[String]) -> Result<Commands, CliParseError> {
    let val = crate::args_table::parse_table_value(
        args,
        "--circle-secret:s,--node-id:s,--virtual-ip:s,--relay=relay_url:s,--ping=ping_target:s,-c=count:2,--count:2,--timeout-ms:u,--wait-peer-ms:u,--serve-secs:u,--no-stun=disable_stun:T,--no-ipv6=enable_ipv6:F",
        TableOpts {
            pos_key: None,
            req_pos: false,
            req_keys: &["circle_secret"],
            default_actor: false,
        },
    )?;
    let s = |k: &str| val.get(k).and_then(serde_json::Value::as_str);
    let u = |k: &str| val.get(k).and_then(serde_json::Value::as_u64);
    let b = |k: &str| val.get(k).and_then(serde_json::Value::as_bool);
    Ok(Commands::ZeroVpsPeer(Box::new(ZeroVpsPeerArgs {
        circle_secret: s("circle_secret").unwrap_or_default().to_string(),
        node_id: s("node_id").unwrap_or("flx-peer").to_string(),
        virtual_ip: s("virtual_ip").unwrap_or("100.64.18.2").to_string(),
        relay_url: s("relay_url").map(str::to_string),
        ping_target: s("ping_target").map(str::to_string),
        count: u("count").unwrap_or(4) as u16,
        timeout_ms: u("timeout_ms").unwrap_or(4000),
        wait_peer_ms: u("wait_peer_ms").unwrap_or(8000),
        serve_secs: u("serve_secs").unwrap_or(0),
        disable_stun: b("disable_stun").unwrap_or(false),
        enable_ipv6: b("enable_ipv6").unwrap_or(true),
    })))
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
