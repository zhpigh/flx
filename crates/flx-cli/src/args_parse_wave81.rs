//! Compact CLI parsers for Wave 81A:
//! - `flxctl mesh path-status [--peer <id>] [--circle <id>]`
//! - `flxctl mesh path-probe --peer <id> [--circle <id>] [--direct-addr <addr>] [--relay-addr <addr>] [--probe-rounds <n>]`
//! - `flxctl circle exit-failover --circle <id> [--requester <id>] [--action <...>] [...]`
//! - `flxctl l1 observability`

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_table::{
    FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table, parse_table_value,
};

const PATH_STATUS_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--peer", "peer_id", FlagKind::Str),
    FlagSpec::new("--peer-id", "peer_id", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
];

const PATH_PROBE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--peer", "peer_id", FlagKind::Str),
    FlagSpec::new("--peer-id", "peer_id", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--direct-addr", "direct_addr", FlagKind::Str),
    FlagSpec::new("--direct", "direct_addr", FlagKind::Str),
    FlagSpec::new("--relay-addr", "relay_addr", FlagKind::Str),
    FlagSpec::new("--relay", "relay_addr", FlagKind::Str),
    FlagSpec::new("--probe-rounds", "probe_rounds", FlagKind::U32),
    FlagSpec::new("--rounds", "probe_rounds", FlagKind::U32),
];

const CIRCLE_FO_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--requester", "requester_peer_id", FlagKind::Str),
    FlagSpec::new("--requester-peer-id", "requester_peer_id", FlagKind::Str),
    FlagSpec::new("--action", "action", FlagKind::Str),
    FlagSpec::new("--peer", "peer_id", FlagKind::Str),
    FlagSpec::new("--peer-id", "peer_id", FlagKind::Str),
    FlagSpec::new("--mode", "mode", FlagKind::Str),
    FlagSpec::new("--target-group-id", "target_group_id", FlagKind::Str),
    FlagSpec::new("--group", "target_group_id", FlagKind::Str),
    FlagSpec::new("--priority", "priority", FlagKind::U16),
    FlagSpec::new("--healthy", "healthy", FlagKind::Bool),
    FlagSpec::new("--rtt-ms", "rtt_ms", FlagKind::U32),
    FlagSpec::new("--actor", "actor_kind", FlagKind::Str),
    FlagSpec::new("--actor-id", "actor_id", FlagKind::Str),
];

#[inline(never)]
pub(crate) fn parse_mesh_path_subcommand(
    sub: &str,
    rest: &[String],
) -> Result<Commands, CliParseError> {
    match sub {
        "path-status" => parse_rpc_table(
            "mesh.path_status",
            rest,
            PATH_STATUS_SPECS,
            TableOpts::EMPTY,
        ),
        "path-probe" => parse_rpc_table(
            "mesh.path_probe",
            rest,
            PATH_PROBE_SPECS,
            TableOpts {
                pos_key: Some("peer_id"),
                req_pos: true,
                ..TableOpts::EMPTY
            },
        ),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'mesh {other}'"
        ))),
    }
}

#[inline(never)]
pub(crate) fn parse_circle_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'circle' (exit-failover)",
        ));
    };
    if sub != "exit-failover" {
        return Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'circle {sub}'"
        )));
    }
    let mut params = parse_table_value(
        rest,
        CIRCLE_FO_SPECS,
        TableOpts {
            pos_key: Some("circle_id"),
            req_pos: true,
            ..TableOpts::EMPTY
        },
    )?;
    if let Some(map) = params.as_object_mut()
        && !map.contains_key("action")
    {
        let eff = if map.contains_key("requester_peer_id") {
            "resolve"
        } else {
            "status"
        };
        map.insert("action".to_string(), Value::String(eff.to_string()));
    }
    Ok(Commands::Rpc {
        method: "circle.exit_failover",
        params,
    })
}

#[inline(never)]
pub(crate) fn parse_l1_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'l1' (observability)",
        ));
    };
    if sub == "observability" {
        parse_empty_rpc("l1.observability", rest)
    } else {
        Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'l1 {sub}'"
        )))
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
        let Commands::Rpc { method, params } = parse_mesh_path_subcommand(
            "path-status",
            &ss(&["--peer", "peer-1", "--circle", "work"]),
        )
        .unwrap() else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "mesh.path_status");
        assert_eq!(params["peer_id"], "peer-1");
        assert_eq!(params["circle_id"], "work");

        let Commands::Rpc { method, params } = parse_mesh_path_subcommand(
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
            panic!("expected Rpc");
        };
        assert_eq!(method, "mesh.path_probe");
        assert_eq!(params["peer_id"], "peer-1");
        assert_eq!(params["circle_id"], "personal");
        assert_eq!(params["direct_addr"], "198.51.100.10:51820");
        assert_eq!(params["probe_rounds"], 6);

        let Commands::Rpc { method, params } = parse_circle_command(&ss(&[
            "exit-failover",
            "--circle",
            "personal",
            "--requester",
            "p-phone",
        ]))
        .unwrap() else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "circle.exit_failover");
        assert_eq!(params["action"], "resolve");
        assert_eq!(params["circle_id"], "personal");
        assert_eq!(params["requester_peer_id"], "p-phone");

        let Commands::Rpc { params, .. } =
            parse_circle_command(&ss(&["exit-failover", "--circle", "personal"])).unwrap()
        else {
            panic!("expected Rpc");
        };
        assert_eq!(params["action"], "status");
        assert_eq!(params["circle_id"], "personal");

        let Commands::Rpc { method, params } = parse_l1_command(&ss(&["observability"])).unwrap()
        else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "l1.observability");
        assert!(params.is_object());
        assert!(parse_l1_command(&ss(&["observability", "--extra"])).is_err());
    }
}
