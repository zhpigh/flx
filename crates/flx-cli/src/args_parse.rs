use std::str::FromStr;

use crate::args::{Cli, CliParseError, Commands, DaemonArgs};
use crate::args_parse_sub::{parse_misc_command, parse_nested_command};

const HELP_TEXT: &str = "flxctl — flx Apache-2.0 single-core VPN & AI-safe network control plane\n\
Usage: flxctl [OPTIONS] <COMMAND>\n\
Global options: --json, --socket <PATH>, --token-file <PATH>, --token <TOK>, --locale <TAG>, -V/--version, -h/--help\n\
Commands: daemon, status, nodes, import, diagnose, mode, confirm, rollback, lease, isolated-proxy,\n\
          audit, theme, locale, protocols, ewma, inbound, killswitch, scene, heal, mesh, intent,\n\
          sysproxy, relay, pair, liquid, route, brain, config, tunnel, conn, roam, network, dns, sub-schedule, failover, circle, l1, capture, sync, stream, transfer, feedback, mcp";

pub(crate) struct Cursor<'a> {
    args: &'a [String],
    pos: usize,
    pub(crate) positional_only: bool,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(args: &'a [String]) -> Self {
        Self {
            args,
            pos: 0,
            positional_only: false,
        }
    }

    pub(crate) fn next_token(&mut self) -> Option<&'a str> {
        let s = self.args.get(self.pos)?.as_str();
        self.pos += 1;
        Some(s)
    }

    #[inline(never)]
    pub(crate) fn take_val(
        &mut self,
        flag: &str,
        inline: Option<&'a str>,
    ) -> Result<String, CliParseError> {
        if let Some(v) = inline {
            return Ok(v.to_string());
        }
        self.next_token()
            .map(str::to_string)
            .ok_or_else(|| CliParseError::err(format!("error: missing value for '{flag}'")))
    }

    #[inline(never)]
    pub(crate) fn take_num<T: FromStr>(
        &mut self,
        flag: &str,
        inline: Option<&'a str>,
    ) -> Result<T, CliParseError> {
        let raw = self.take_val(flag, inline)?;
        raw.parse::<T>()
            .map_err(|_| CliParseError::err(format!("error: invalid value '{raw}' for '{flag}'")))
    }

    #[inline(never)]
    pub(crate) fn take_bool(
        &mut self,
        flag: &str,
        inline: Option<&'a str>,
    ) -> Result<bool, CliParseError> {
        let raw = self.take_val(flag, inline)?;
        match raw.as_str() {
            "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            _ => Err(CliParseError::err(format!(
                "error: invalid boolean '{raw}' for '{flag}'"
            ))),
        }
    }
}

#[inline(never)]
pub(crate) fn split_flag(tok: &str) -> (&str, Option<&str>) {
    match tok.split_once('=') {
        Some((k, v)) => (k, Some(v)),
        None => (tok, None),
    }
}

#[inline(never)]
pub(crate) fn req_pos(pos: &mut Vec<String>, name: &str) -> Result<String, CliParseError> {
    if pos.is_empty() {
        return Err(CliParseError::err(format!(
            "error: missing required argument <{name}>"
        )));
    }
    Ok(pos.remove(0))
}

#[inline(never)]
pub(crate) fn no_extra_pos(pos: &[String]) -> Result<(), CliParseError> {
    if let Some(extra) = pos.first() {
        return Err(CliParseError::err(format!(
            "error: unexpected argument '{extra}'"
        )));
    }
    Ok(())
}

#[cold]
#[inline(never)]
pub(crate) fn unexpected_flag(flag: &str) -> CliParseError {
    CliParseError::err(format!("error: unexpected argument '{flag}'"))
}

#[derive(Default)]
struct Globals {
    json: bool,
    socket: Option<String>,
    token_file: Option<String>,
    token: Option<String>,
    locale: Option<String>,
}

fn extract_globals(raw: &[String]) -> Result<(Globals, Vec<String>), CliParseError> {
    let mut g = Globals::default();
    let mut rest = Vec::with_capacity(raw.len());
    let mut cur = Cursor::new(raw);
    while let Some(tok) = cur.next_token() {
        if cur.positional_only {
            rest.push(tok.to_string());
            continue;
        }
        if tok == "--" {
            cur.positional_only = true;
            rest.push(tok.to_string());
            continue;
        }
        if tok == "-h" || tok == "--help" {
            return Err(CliParseError::help(HELP_TEXT));
        }
        if (tok == "-V" || tok == "--version") && rest.is_empty() {
            return Err(CliParseError::help(format!(
                "flxctl {}",
                env!("CARGO_PKG_VERSION")
            )));
        }
        let (flag, inline) = split_flag(tok);
        match flag {
            "--json" => g.json = true,
            "--socket" => g.socket = Some(cur.take_val(flag, inline)?),
            "--token-file" => g.token_file = Some(cur.take_val(flag, inline)?),
            "--token" => g.token = Some(cur.take_val(flag, inline)?),
            "--locale" => g.locale = Some(cur.take_val(flag, inline)?),
            _ => rest.push(tok.to_string()),
        }
    }
    Ok((g, rest))
}

pub fn parse_cli_args(raw: &[String]) -> Result<Cli, CliParseError> {
    let (g, rest) = extract_globals(raw)?;
    let Some((cmd_name, sub_args)) = rest.split_first() else {
        return Err(CliParseError::err(HELP_TEXT));
    };
    let command = parse_command(cmd_name, sub_args)?;
    let (default_sock, default_tok) = if matches!(command, Commands::Daemon(_)) {
        (
            flx_daemon::default_socket_path(),
            flx_daemon::default_token_file(),
        )
    } else {
        flx_daemon::default_client_socket_and_token()
    };
    Ok(Cli {
        json: g.json,
        socket: g
            .socket
            .unwrap_or_else(|| default_sock.to_string_lossy().into_owned()),
        token_file: g
            .token_file
            .unwrap_or_else(|| default_tok.to_string_lossy().into_owned()),
        token: g.token,
        locale: g.locale,
        command,
    })
}

fn parse_command(name: &str, args: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(args);
    let mut pos: Vec<String> = Vec::new();
    match name {
        "daemon" => {
            let (mut profile, mut confirm_ms, mut mixed_listen, mut sysproxy, mut snap) =
                (None, 10_000u64, None, false, None);
            while let Some(tok) = cur.next_token() {
                let (f, v) = split_flag(tok);
                match f {
                    "--profile" => profile = Some(cur.take_val(f, v)?),
                    "--confirm-ms" => confirm_ms = cur.take_num(f, v)?,
                    "--mixed-listen" => mixed_listen = Some(cur.take_val(f, v)?),
                    "--sysproxy" => sysproxy = true,
                    "--sysproxy-snapshot" => snap = Some(cur.take_val(f, v)?),
                    _ => return Err(unexpected_flag(tok)),
                }
            }
            Ok(Commands::Daemon(Box::new(DaemonArgs {
                profile,
                confirm_ms,
                mixed_listen,
                sysproxy,
                sysproxy_snapshot: snap,
            })))
        }
        "status" | "protocols" | "ewma" => {
            let expected = if name == "ewma" {
                "--probe"
            } else {
                "--offline"
            };
            let mut flag = false;
            while let Some(tok) = cur.next_token() {
                if tok == expected {
                    flag = true;
                } else {
                    return Err(unexpected_flag(tok));
                }
            }
            Ok(match name {
                "status" => Commands::Status { offline: flag },
                "protocols" => Commands::Protocols { offline: flag },
                _ => Commands::Ewma { probe: flag },
            })
        }
        "nodes" | "audit" | "inbound" => {
            if let Some(tok) = cur.next_token() {
                return Err(unexpected_flag(tok));
            }
            Ok(match name {
                "nodes" => Commands::Nodes,
                "audit" => Commands::Audit,
                _ => Commands::Inbound,
            })
        }
        "import" | "theme" | "locale" => {
            for tok in args {
                if tok != "--" {
                    pos.push(tok.clone());
                }
            }
            let val = req_pos(&mut pos, name)?;
            no_extra_pos(&pos)?;
            Ok(match name {
                "import" => Commands::Import { source: val },
                "theme" => Commands::Theme { value: val },
                _ => Commands::Locale { value: val },
            })
        }
        "diagnose" => {
            let mut timeout_ms = 2000u64;
            while let Some(tok) = cur.next_token() {
                if tok == "--" {
                    cur.positional_only = true;
                } else if !cur.positional_only && tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    if f == "--timeout-ms" {
                        timeout_ms = cur.take_num(f, v)?;
                    } else {
                        return Err(unexpected_flag(tok));
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let url = req_pos(&mut pos, "url")?;
            no_extra_pos(&pos)?;
            Ok(Commands::Diagnose { url, timeout_ms })
        }
        "mode" => {
            let (mut actor, mut reason) = ("human".to_string(), "cli mode switch".to_string());
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    match f {
                        "--actor" => actor = cur.take_val(f, v)?,
                        "--reason" => reason = cur.take_val(f, v)?,
                        _ => return Err(unexpected_flag(tok)),
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let mode = req_pos(&mut pos, "mode")?;
            no_extra_pos(&pos)?;
            Ok(Commands::Mode {
                mode,
                actor,
                reason,
            })
        }
        "confirm" => {
            let mut actor = "ai".to_string();
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    if f == "--actor" {
                        actor = cur.take_val(f, v)?;
                    } else {
                        return Err(unexpected_flag(tok));
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let tx_id = req_pos(&mut pos, "tx_id")?;
            no_extra_pos(&pos)?;
            Ok(Commands::Confirm { tx_id, actor })
        }
        "rollback" => {
            let mut reason = "cli rollback".to_string();
            while let Some(tok) = cur.next_token() {
                if tok.starts_with("--") {
                    let (f, v) = split_flag(tok);
                    if f == "--reason" {
                        reason = cur.take_val(f, v)?;
                    } else {
                        return Err(unexpected_flag(tok));
                    }
                } else {
                    pos.push(tok.to_string());
                }
            }
            let snapshot_id = if pos.is_empty() {
                None
            } else {
                Some(pos.remove(0))
            };
            no_extra_pos(&pos)?;
            Ok(Commands::Rollback {
                snapshot_id,
                reason,
            })
        }
        "killswitch" | "scene" | "heal" | "relay" | "mcp" => parse_misc_command(name, args),
        "lease" | "isolated-proxy" | "mesh" | "intent" | "sysproxy" | "pair" | "liquid"
        | "route" => parse_nested_command(name, args),
        "brain" => crate::args_parse_brain::parse_brain_command(args),
        "config" => crate::args_parse_config::parse_config_command(args),
        "tunnel" => crate::args_parse_tunnel::parse_tunnel_command(args),
        "conn" => crate::args_parse_conn::parse_conn_command(args),
        "roam" => crate::args_parse_roam::parse_roam_command(args),
        "network" => crate::args_parse_roam::parse_network_command(args),
        "dns" => crate::args_parse_dns::parse_dns_command(args),
        "sub-schedule" => crate::args_parse_wave74::parse_sub_schedule_command(args),
        "failover" => crate::args_parse_wave74::parse_failover_command(args),
        "circle" => crate::args_parse_wave81::parse_circle_command(args),
        "l1" => crate::args_parse_wave81::parse_l1_command(args),
        "capture" => crate::args_parse_capture::parse_capture_command(args),
        "sync" => crate::args_parse_sync::parse_sync_command(args),
        "stream" => crate::args_parse_stream::parse_stream_command(args),
        "transfer" => crate::args_parse_transfer::parse_transfer_command(args),
        "feedback" => crate::args_parse_feedback::parse_feedback_command(args),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand '{other}'"
        ))),
    }
}
