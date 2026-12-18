use crate::args::{
    CliParseError, Commands, IntentCommands, IsolatedProxyCommands, LeaseCommands, LiquidCommands,
    MeshCommands, PairCommands, RelayArgs, RouteCommands, SysproxyCommands,
};
use crate::args_parse::{Cursor, no_extra_pos, req_pos, split_flag, unexpected_flag};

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
        ("lease", "list") => Ok(Commands::Lease {
            action: LeaseCommands::List,
        }),
        ("lease", "revoke") => Ok(Commands::Lease {
            action: LeaseCommands::Revoke {
                lease_id: req_pos(&mut rest.to_vec(), "lease_id")?,
            },
        }),
        ("isolated-proxy", "list") => Ok(Commands::IsolatedProxy {
            action: Box::new(IsolatedProxyCommands::List),
        }),
        ("isolated-proxy", "revoke") => Ok(Commands::IsolatedProxy {
            action: Box::new(IsolatedProxyCommands::Revoke {
                proxy_id: req_pos(&mut rest.to_vec(), "proxy_id")?,
            }),
        }),
        ("isolated-proxy", "create") => {
            let (mut outbound, mut ttl, mut reason, mut actor) = (
                "direct".to_string(),
                120u64,
                "cli isolated proxy".to_string(),
                "ai".to_string(),
            );
            while let Some(tok) = cur.next_token() {
                let (f, v) = split_flag(tok);
                match f {
                    "--outbound" => outbound = cur.take_val(f, v)?,
                    "--ttl" => ttl = cur.take_num(f, v)?,
                    "--reason" => reason = cur.take_val(f, v)?,
                    "--actor" => actor = cur.take_val(f, v)?,
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(Commands::IsolatedProxy {
                action: Box::new(IsolatedProxyCommands::Create {
                    outbound,
                    ttl,
                    reason,
                    actor,
                }),
            })
        }
        ("mesh", "status") => Ok(Commands::Mesh {
            action: Box::new(MeshCommands::Status),
        }),
        ("mesh", "peers") => Ok(Commands::Mesh {
            action: Box::new(MeshCommands::Peers),
        }),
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
            Ok(Commands::Mesh {
                action: Box::new(MeshCommands::Expose {
                    port,
                    allowed_peers,
                    label,
                    actor,
                    allow_high_risk,
                }),
            })
        }
        ("intent", "connect") => {
            let (mut region, mut capability, mut qos, mut max_latency_ms) =
                (None, None, None, None);
            let (mut ttl, mut actor, mut reason) =
                (120u64, "ai".to_string(), "cli intent connect".to_string());
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    match f {
                        "--region" => region = Some(cur.take_val(f, v)?),
                        "--capability" => capability = Some(cur.take_val(f, v)?),
                        "--qos" => qos = Some(cur.take_val(f, v)?),
                        "--max-latency-ms" => max_latency_ms = Some(cur.take_num(f, v)?),
                        "--ttl" => ttl = cur.take_num(f, v)?,
                        "--actor" => actor = cur.take_val(f, v)?,
                        "--reason" => reason = cur.take_val(f, v)?,
                        _ => return Err(unexpected_flag(tok)),
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let target = req_pos(&mut pos, "target")?;
            no_extra_pos(&pos)?;
            Ok(Commands::Intent {
                action: Box::new(IntentCommands::Connect {
                    target,
                    region,
                    capability,
                    qos,
                    max_latency_ms,
                    ttl,
                    actor,
                    reason,
                }),
            })
        }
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
        ("pair", "inspect") => {
            let uri = req_pos(&mut rest.to_vec(), "uri")?;
            Ok(Commands::Pair {
                action: PairCommands::Inspect { uri },
            })
        }
        ("liquid", "status") => Ok(Commands::Liquid {
            action: LiquidCommands::Status,
        }),
        ("liquid", "route") => {
            let mut qos = None;
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    if f == "--qos" {
                        qos = Some(cur.take_val(f, v)?);
                    } else {
                        return Err(unexpected_flag(tok));
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let target = req_pos(&mut pos, "target")?;
            no_extra_pos(&pos)?;
            Ok(Commands::Liquid {
                action: LiquidCommands::Route { target, qos },
            })
        }
        ("route", "ladder-status") | ("route", "ladder") => {
            let (mut group_id, mut scope) = (None, None);
            while let Some(tok) = cur.next_token() {
                let (f, v) = split_flag(tok);
                match f {
                    "--group" | "--group-id" => group_id = Some(cur.take_val(f, v)?),
                    "--scope" => scope = Some(cur.take_val(f, v)?),
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(Commands::Route {
                action: RouteCommands::LadderStatus { group_id, scope },
            })
        }
        _ => Err(CliParseError::err(format!(
            "error: unrecognized subcommand '{group} {sub}'"
        ))),
    }
}

pub(crate) fn parse_misc_command(name: &str, args: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(args);
    let mut pos = Vec::new();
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
            Ok(Commands::Killswitch { armed, healthy })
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
            Ok(Commands::Scene { ssid, interface })
        }
        "heal" => {
            let (mut timeout_ms, mut min_kbps) = (1500u64, 100u32);
            while let Some(tok) = cur.next_token() {
                match split_flag(tok) {
                    ("--timeout-ms", v) => timeout_ms = cur.take_num("--timeout-ms", v)?,
                    ("--min-kbps", v) => min_kbps = cur.take_num("--min-kbps", v)?,
                    _ if tok.starts_with("--") => return Err(unexpected_flag(tok)),
                    _ => pos.push(tok.to_string()),
                }
            }
            let target = req_pos(&mut pos, "target")?;
            no_extra_pos(&pos)?;
            Ok(Commands::Heal {
                target,
                timeout_ms,
                min_kbps,
            })
        }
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
