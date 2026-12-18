use flx_core::cjson as json;

use crate::args::{CliParseError, Commands, PairCommands, RelayArgs, SysproxyCommands};
use crate::args_parse::{Cursor, no_extra_pos, req_pos, split_flag, unexpected_flag};
use crate::args_table::{
    DefaultVal, FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table,
    parse_rpc_table_defaults,
};

pub(crate) fn parse_nested_command(
    group: &str,
    args: &[String],
) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(format!(
            "error: missing subcommand for '{group}'"
        )));
    };
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    match (group, sub.as_str()) {
        ("lease", "list") => Ok(Commands::Rpc {
            method: "lease.list",
            params: json!({}),
        }),
        ("lease", "revoke") => Ok(Commands::Rpc {
            method: "lease.revoke",
            params: json!({
                "lease_id": req_pos(&mut rest.to_vec(), "lease_id")?,
                "actor_kind": "human",
                "actor_id": "cli"
            }),
        }),
        ("isolated-proxy", "list") => Ok(Commands::Rpc {
            method: "isolated_proxy.list",
            params: json!({}),
        }),
        ("isolated-proxy", "revoke") => Ok(Commands::Rpc {
            method: "isolated_proxy.revoke",
            params: json!({
                "proxy_id": req_pos(&mut rest.to_vec(), "proxy_id")?,
                "actor_kind": "human",
                "actor_id": "cli"
            }),
        }),
        ("isolated-proxy", "create") => parse_rpc_table_defaults(
            "isolated_proxy.create",
            rest,
            &[
                FlagSpec::new("--outbound", "outbound", FlagKind::Str),
                FlagSpec::new("--ttl", "ttl_secs", FlagKind::U64),
                FlagSpec::new("--reason", "reason", FlagKind::Str),
                FlagSpec::new("--actor", "actor_kind", FlagKind::Str),
            ],
            TableOpts::EMPTY,
            &[
                ("outbound", DefaultVal::Str("direct")),
                ("ttl_secs", DefaultVal::U64(120)),
                ("reason", DefaultVal::Str("cli isolated proxy")),
                ("actor_kind", DefaultVal::Str("ai")),
                ("actor_id", DefaultVal::Str("cli")),
            ],
        ),
        ("mesh", "status") => parse_empty_rpc("mesh.status", rest),
        ("mesh", "peers") => parse_empty_rpc("mesh.peers", rest),
        ("mesh", "path-status" | "path-probe") => {
            crate::args_parse_wave81::parse_mesh_path_subcommand(sub, rest)
        }
        ("mesh", "expose") => {
            let (mut allowed_peers, mut label, mut actor, mut allow_high_risk) = (
                Vec::new(),
                "mesh-service".to_string(),
                "human".to_string(),
                false,
            );
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    match f {
                        "--peer" => allowed_peers.push(cur.take_val(f, v)?),
                        "--label" => label = cur.take_val(f, v)?,
                        "--actor" => actor = cur.take_val(f, v)?,
                        "--allow-high-risk" => allow_high_risk = true,
                        _ => return Err(unexpected_flag(tok)),
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let port_str = req_pos(&mut pos, "port")?;
            no_extra_pos(&pos)?;
            let port = port_str
                .parse::<u16>()
                .map_err(|_| CliParseError::err(format!("error: invalid port '{port_str}'")))?;
            Ok(Commands::Rpc {
                method: "mesh.expose",
                params: json!({
                    "port": port,
                    "allowed_peers": allowed_peers,
                    "label": label,
                    "allow_high_risk": allow_high_risk,
                    "actor_kind": actor,
                    "actor_id": "cli",
                    "reason": "cli mesh expose"
                }),
            })
        }
        ("intent", "connect") => parse_rpc_table_defaults(
            "intent.connect",
            rest,
            &[
                FlagSpec::new("--region", "preferred_region", FlagKind::Str),
                FlagSpec::new("--capability", "capability", FlagKind::Str),
                FlagSpec::new("--qos", "qos_class", FlagKind::Str),
                FlagSpec::new("--max-latency-ms", "max_latency_ms", FlagKind::U32),
                FlagSpec::new("--ttl", "ttl_secs", FlagKind::U64),
                FlagSpec::new("--actor", "actor_kind", FlagKind::Str),
                FlagSpec::new("--reason", "reason", FlagKind::Str),
            ],
            TableOpts {
                pos_key: Some("target"),
                req_pos: true,
                ..TableOpts::EMPTY
            },
            &[
                ("ttl_secs", DefaultVal::U64(120)),
                ("actor_kind", DefaultVal::Str("ai")),
                ("actor_id", DefaultVal::Str("cli")),
                ("reason", DefaultVal::Str("cli intent connect")),
            ],
        ),
        ("sysproxy", "status") | ("sysproxy", "restore") => {
            let (mut offline, mut snapshot) = (false, None);
            while let Some(tok) = cur.next_token() {
                let (f, v) = split_flag(tok);
                match f {
                    "--offline" => offline = true,
                    "--snapshot" => snapshot = Some(cur.take_val(f, v)?),
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(Commands::Sysproxy {
                action: if sub == "status" {
                    SysproxyCommands::Status { offline, snapshot }
                } else {
                    SysproxyCommands::Restore { offline, snapshot }
                },
            })
        }
        ("pair", "create") => {
            let (mut relay, mut ttl_secs) = (None, 300u64);
            while let Some(tok) = cur.next_token() {
                let (f, v) = split_flag(tok);
                match f {
                    "--relay" => relay = Some(cur.take_val(f, v)?),
                    "--ttl-secs" => ttl_secs = cur.take_num(f, v)?,
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(Commands::Pair {
                action: PairCommands::Create { relay, ttl_secs },
            })
        }
        ("pair", "inspect") => Ok(Commands::Pair {
            action: PairCommands::Inspect {
                uri: req_pos(&mut rest.to_vec(), "uri")?,
            },
        }),
        ("liquid", "status") => Ok(Commands::Rpc {
            method: "liquid.status",
            params: json!({}),
        }),
        ("liquid", "route") => parse_rpc_table(
            "liquid.route",
            rest,
            &[FlagSpec::new("--qos", "qos_class", FlagKind::Str)],
            TableOpts {
                pos_key: Some("target"),
                req_pos: true,
                ..TableOpts::EMPTY
            },
        ),
        ("route", "ladder-status") | ("route", "ladder") => parse_rpc_table(
            "route.ladder_status",
            rest,
            &[
                FlagSpec::new("--group", "group_id", FlagKind::Str),
                FlagSpec::new("--group-id", "group_id", FlagKind::Str),
                FlagSpec::new("--scope", "scope", FlagKind::Str),
            ],
            TableOpts::EMPTY,
        ),
        _ => Err(CliParseError::err(format!(
            "error: unrecognized subcommand '{group} {sub}'"
        ))),
    }
}

pub(crate) fn parse_misc_command(name: &str, args: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(args);
    match name {
        "killswitch" => {
            let (mut armed, mut healthy) = (None, None);
            while let Some(tok) = cur.next_token() {
                match split_flag(tok) {
                    ("--armed", v) => armed = Some(cur.take_bool("--armed", v)?),
                    ("--healthy", v) => healthy = Some(cur.take_bool("--healthy", v)?),
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(if armed.is_some() || healthy.is_some() {
                Commands::Rpc {
                    method: "killswitch.set",
                    params: json!({ "armed": armed, "tunnel_healthy": healthy }),
                }
            } else {
                Commands::Rpc {
                    method: "killswitch.status",
                    params: json!({}),
                }
            })
        }
        "scene" => {
            let (mut ssid, mut interface) = (None, None);
            while let Some(tok) = cur.next_token() {
                match split_flag(tok) {
                    ("--ssid", v) => ssid = Some(cur.take_val("--ssid", v)?),
                    ("--interface", v) => interface = Some(cur.take_val("--interface", v)?),
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(if ssid.is_some() || interface.is_some() {
                Commands::Rpc {
                    method: "scene.evaluate",
                    params: json!({ "ssid": ssid, "interface": interface, "apply": true }),
                }
            } else {
                Commands::Rpc {
                    method: "scene.status",
                    params: json!({}),
                }
            })
        }
        "heal" => parse_rpc_table_defaults(
            "heal.run",
            args,
            &[
                FlagSpec::new("--timeout-ms", "timeout_ms", FlagKind::U64),
                FlagSpec::new("--min-kbps", "min_throughput_kbps", FlagKind::U32),
            ],
            TableOpts {
                pos_key: Some("target"),
                req_pos: true,
                ..TableOpts::EMPTY
            },
            &[
                ("timeout_ms", DefaultVal::U64(1500)),
                ("min_throughput_kbps", DefaultVal::U64(100)),
                ("actor_kind", DefaultVal::Str("human")),
                ("actor_id", DefaultVal::Str("cli")),
            ],
        ),
        "relay" => {
            let (mut listen, mut max_peers, mut idle_timeout_secs, mut resume_grace_secs) =
                ("127.0.0.1:0".to_string(), 1024usize, 60u64, 30u64);
            while let Some(tok) = cur.next_token() {
                match split_flag(tok) {
                    ("--listen", v) => listen = cur.take_val("--listen", v)?,
                    ("--max-peers", v) => max_peers = cur.take_num("--max-peers", v)?,
                    ("--idle-timeout-secs", v) => {
                        idle_timeout_secs = cur.take_num("--idle-timeout-secs", v)?
                    }
                    ("--resume-grace-secs", v) => {
                        resume_grace_secs = cur.take_num("--resume-grace-secs", v)?
                    }
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(Commands::Relay(Box::new(RelayArgs {
                listen,
                max_peers,
                idle_timeout_secs,
                resume_grace_secs,
            })))
        }
        "mcp" => {
            let mut confirm_ms = 10_000u64;
            while let Some(tok) = cur.next_token() {
                match split_flag(tok) {
                    ("--confirm-ms", v) => confirm_ms = cur.take_num("--confirm-ms", v)?,
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(Commands::Mcp { confirm_ms })
        }
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand '{other}'"
        ))),
    }
}
