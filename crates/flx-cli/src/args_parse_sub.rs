use serde_json::Value;

use crate::args::{CliParseError, Commands, PairCommands, RelayArgs, SysproxyCommands};
use crate::args_parse::{Cursor, req_pos, split_flag, unexpected_flag};
use crate::args_table::{
    DefaultVal, FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table,
    parse_rpc_table_defaults, parse_table_value,
};

#[inline(never)]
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
    match (group, sub.as_str()) {
        ("lease", "list") => parse_empty_rpc("lease.list", rest),
        ("lease", "revoke") => parse_rpc_table(
            "lease.revoke",
            rest,
            &[],
            TableOpts {
                pos_key: Some("lease_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        ("isolated-proxy", "list") => parse_empty_rpc("isolated_proxy.list", rest),
        ("isolated-proxy", "revoke") => parse_rpc_table(
            "isolated_proxy.revoke",
            rest,
            &[],
            TableOpts {
                pos_key: Some("proxy_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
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
            let mut val = parse_table_value(
                rest,
                &[
                    FlagSpec::new("--peer", "allowed_peers", FlagKind::StrList),
                    FlagSpec::new("--label", "label", FlagKind::Str),
                    FlagSpec::new(
                        "--allow-high-risk",
                        "allow_high_risk",
                        FlagKind::ConstBool(true),
                    ),
                ],
                TableOpts {
                    pos_key: Some("port"),
                    req_pos: true,
                    req_keys: &[],
                    default_actor: true,
                },
            )?;
            let map = val.as_object_mut().unwrap();
            let port_str = map
                .get("port")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let port = port_str
                .parse::<u16>()
                .map_err(|_| CliParseError::err(format!("error: invalid port '{port_str}'")))?;
            map.insert("port".to_string(), Value::from(port));
            map.entry("allowed_peers".to_string())
                .or_insert_with(|| Value::Array(Vec::new()));
            map.entry("label".to_string())
                .or_insert_with(|| Value::String("mesh-service".to_string()));
            map.entry("allow_high_risk".to_string())
                .or_insert(Value::Bool(false));
            map.entry("reason".to_string())
                .or_insert_with(|| Value::String("cli mesh expose".to_string()));
            Ok(Commands::Rpc {
                method: "mesh.expose",
                params: val,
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
        ("liquid", "status") => parse_empty_rpc("liquid.status", rest),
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
        ("route", "evolve-status") => parse_rpc_table(
            "route.evolve_status",
            rest,
            &[
                FlagSpec::new("--limit", "limit", FlagKind::U64),
                FlagSpec::new("--target", "target", FlagKind::Str),
            ],
            TableOpts {
                pos_key: Some("target"),
                ..TableOpts::EMPTY
            },
        ),
        ("route", "evolve-reset") => parse_rpc_table(
            "route.evolve_reset",
            rest,
            &[
                FlagSpec::new("--target", "target", FlagKind::Str),
                FlagSpec::new("--reason", "reason", FlagKind::Str),
            ],
            TableOpts {
                pos_key: Some("target"),
                default_actor: true,
                ..TableOpts::EMPTY
            },
        ),
        ("route", "evolve-observe") => parse_rpc_table(
            "route.evolve_observe",
            rest,
            &[
                FlagSpec::new("--target", "target", FlagKind::Str),
                FlagSpec::new("--exit", "exit_name", FlagKind::Str),
                FlagSpec::new("--exit-name", "exit_name", FlagKind::Str),
                FlagSpec::new("--tier", "ladder_tier", FlagKind::Str),
                FlagSpec::new("--ttfb-ms", "ttfb_ms", FlagKind::U64),
                FlagSpec::new("--loss-bps", "loss_bps", FlagKind::U64),
                FlagSpec::new("--rst-count", "rst_count", FlagKind::U64),
                FlagSpec::new("--dpi", "dpi_intercepted", FlagKind::BoolOptTrue),
                FlagSpec::new("--now-ms", "now_ms", FlagKind::U64),
            ],
            TableOpts {
                pos_key: Some("target"),
                req_pos: true,
                default_actor: true,
                ..TableOpts::EMPTY
            },
        ),
        _ => Err(CliParseError::err(format!(
            "error: unrecognized subcommand '{group} {sub}'"
        ))),
    }
}

#[inline(never)]
pub(crate) fn parse_misc_command(name: &str, args: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(args);
    match name {
        "killswitch" => {
            let params = parse_table_value(
                args,
                &[
                    FlagSpec::new("--armed", "armed", FlagKind::Bool),
                    FlagSpec::new("--healthy", "tunnel_healthy", FlagKind::Bool),
                ],
                TableOpts::EMPTY,
            )?;
            let method = if params.as_object().is_some_and(|m| !m.is_empty()) {
                "killswitch.set"
            } else {
                "killswitch.status"
            };
            Ok(Commands::Rpc { method, params })
        }
        "scene" => {
            let mut params = parse_table_value(
                args,
                &[
                    FlagSpec::new("--ssid", "ssid", FlagKind::Str),
                    FlagSpec::new("--interface", "interface", FlagKind::Str),
                ],
                TableOpts::EMPTY,
            )?;
            let method = if let Some(m) = params.as_object_mut()
                && !m.is_empty()
            {
                m.insert("apply".to_string(), Value::Bool(true));
                "scene.evaluate"
            } else {
                "scene.status"
            };
            Ok(Commands::Rpc { method, params })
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
