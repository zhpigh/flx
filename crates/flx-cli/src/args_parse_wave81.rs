//! Compact CLI parsers for Wave 81A:
//! - `flxctl mesh path-status [--peer <id>] [--circle <id>]`
//! - `flxctl mesh path-probe --peer <id> [--circle <id>] [--direct-addr <addr>] [--relay-addr <addr>] [--probe-rounds <n>]`
//! - `flxctl circle exit-failover --circle <id> [--requester <id>] [--action <...>] [...]`

use serde_json::Value;

use crate::args::{CliParseError, Commands, MeshCommands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

#[inline(never)]
pub(crate) fn parse_mesh_path_subcommand(
    sub: &str,
    rest: &[String],
) -> Result<Commands, CliParseError> {
    match sub {
        "path-status" => parse_mesh_path_status(rest),
        "path-probe" => parse_mesh_path_probe(rest),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'mesh {other}'"
        ))),
    }
}

fn parse_mesh_path_status(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let (mut peer_id, mut circle_id) = (None, None);
    while let Some(tok) = cur.next_token() {
        let (f, v) = split_flag(tok);
        match f {
            "--peer" | "--peer-id" => peer_id = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    Ok(Commands::Mesh {
        action: Box::new(MeshCommands::PathStatus { peer_id, circle_id }),
    })
}

fn parse_mesh_path_probe(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut peer_id, mut circle_id, mut direct_addr, mut relay_addr, mut probe_rounds) =
        (None, None, None, None, None);
    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--peer" | "--peer-id" => peer_id = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--direct-addr" | "--direct" => direct_addr = Some(cur.take_val(f, v)?),
            "--relay-addr" | "--relay" => relay_addr = Some(cur.take_val(f, v)?),
            "--probe-rounds" | "--rounds" => probe_rounds = Some(cur.take_num::<u32>(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let peer_id = peer_id
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required --peer <id>"))?;
    no_extra_pos(&pos)?;
    Ok(Commands::Mesh {
        action: Box::new(MeshCommands::PathProbe {
            peer_id,
            circle_id,
            direct_addr,
            relay_addr,
            probe_rounds,
        }),
    })
}

#[inline(never)]
pub(crate) fn parse_circle_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'circle' (exit-failover)",
        ));
    };
    match sub.as_str() {
        "exit-failover" => parse_circle_exit_failover(rest),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'circle {other}'"
        ))),
    }
}

fn parse_circle_exit_failover(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut circle_id, mut requester, mut action, mut peer_id) = (None, None, None, None);
    let (mut mode, mut target_group_id, mut priority, mut healthy, mut rtt_ms) =
        (None, None, None, None, None);
    let (mut actor, mut actor_id) = (None, None);

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--requester" | "--requester-peer-id" => requester = Some(cur.take_val(f, v)?),
            "--action" => action = Some(cur.take_val(f, v)?),
            "--peer" | "--peer-id" => peer_id = Some(cur.take_val(f, v)?),
            "--mode" => mode = Some(cur.take_val(f, v)?),
            "--target-group-id" | "--group" => target_group_id = Some(cur.take_val(f, v)?),
            "--priority" => priority = Some(cur.take_num::<u16>(f, v)?),
            "--healthy" => healthy = Some(cur.take_bool(f, v)?),
            "--rtt-ms" => rtt_ms = Some(cur.take_num::<u32>(f, v)?),
            "--actor" => actor = Some(cur.take_val(f, v)?),
            "--actor-id" => actor_id = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let circle_id = circle_id
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required --circle <id>"))?;
    no_extra_pos(&pos)?;

    let effective_action = action.unwrap_or_else(|| {
        if requester.is_some() {
            "resolve".to_string()
        } else {
            "status".to_string()
        }
    });
    let mut pairs: Vec<(&str, Value)> = vec![
        ("action", Value::String(effective_action)),
        ("circle_id", Value::String(circle_id)),
    ];
    if let Some(rq) = requester {
        pairs.push(("requester_peer_id", Value::String(rq)));
    }
    if let Some(pid) = peer_id {
        pairs.push(("peer_id", Value::String(pid)));
    }
    if let Some(m) = mode {
        pairs.push(("mode", Value::String(m)));
    }
    if let Some(gid) = target_group_id {
        pairs.push(("target_group_id", Value::String(gid)));
    }
    if let Some(pr) = priority {
        pairs.push(("priority", Value::from(pr)));
    }
    if let Some(h) = healthy {
        pairs.push(("healthy", Value::Bool(h)));
    }
    if let Some(rtt) = rtt_ms {
        pairs.push(("rtt_ms", Value::from(rtt)));
    }
    if let Some(a) = actor {
        pairs.push(("actor_kind", Value::String(a)));
    }
    if let Some(aid) = actor_id {
        pairs.push(("actor_id", Value::String(aid)));
    }
    Ok(Commands::Circle {
        method: "circle.exit_failover",
        params: flx_core::json_obj(&mut pairs),
    })
}

#[inline(never)]
pub(crate) fn parse_l1_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'l1' (observability)",
        ));
    };
    match sub.as_str() {
        "observability" => {
            if let Some(tok) = rest.first() {
                return Err(unexpected_flag(tok));
            }
            Ok(Commands::L1 {
                method: "l1.observability",
                params: flx_core::json_empty_obj(),
            })
        }
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'l1 {other}'"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ss(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_mesh_path_status_probe_and_circle_exit_failover() {
        let Commands::Mesh { action } = parse_mesh_path_subcommand(
            "path-status",
            &ss(&["--peer", "peer-1", "--circle", "work"]),
        )
        .unwrap() else {
            panic!("expected Mesh");
        };
        assert!(matches!(
            *action,
            MeshCommands::PathStatus {
                peer_id: Some(ref p),
                circle_id: Some(ref c),
            } if p == "peer-1" && c == "work"
        ));

        let Commands::Mesh { action } = parse_mesh_path_subcommand(
            "path-probe",
            &ss(&[
                "--peer",
                "peer-1",
                "--circle",
                "personal",
                "--direct-addr",
                "198.51.100.10:51820",
                "--probe-rounds",
                "6",
            ]),
        )
        .unwrap() else {
            panic!("expected Mesh");
        };
        assert!(matches!(
            *action,
            MeshCommands::PathProbe {
                ref peer_id,
                circle_id: Some(ref c),
                direct_addr: Some(ref d),
                relay_addr: None,
                probe_rounds: Some(6),
            } if peer_id == "peer-1" && c == "personal" && d == "198.51.100.10:51820"
        ));

        let Commands::Circle { method, params } = parse_circle_command(&ss(&[
            "exit-failover",
            "--circle",
            "personal",
            "--requester",
            "p-phone",
        ]))
        .unwrap() else {
            panic!("expected Circle");
        };
        assert_eq!(method, "circle.exit_failover");
        assert_eq!(params["action"], "resolve");
        assert_eq!(params["circle_id"], "personal");
        assert_eq!(params["requester_peer_id"], "p-phone");

        let Commands::Circle { params, .. } =
            parse_circle_command(&ss(&["exit-failover", "--circle", "personal"])).unwrap()
        else {
            panic!("expected Circle");
        };
        assert_eq!(params["action"], "status");
        assert_eq!(params["circle_id"], "personal");

        let Commands::L1 { method, params } = parse_l1_command(&ss(&["observability"])).unwrap()
        else {
            panic!("expected L1");
        };
        assert_eq!(method, "l1.observability");
        assert!(params.is_object());
        assert!(parse_l1_command(&ss(&["observability", "--extra"])).is_err());
    }
}
