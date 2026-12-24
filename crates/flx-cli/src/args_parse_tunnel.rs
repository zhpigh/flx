//! Compact CLI parser for `flxctl tunnel open|close|list` (Wave 55 `flx-link-core`).

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_rpc_table};

const OPEN_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--target", "target", FlagKind::Str),
    FlagSpec::new("--ttl", "ttl_secs", FlagKind::U64),
    FlagSpec::new("--ttl-secs", "ttl_secs", FlagKind::U64),
    FlagSpec::new("--via", "via", FlagKind::Str),
    FlagSpec::new("--qos", "qos_class", FlagKind::Str),
    FlagSpec::new("--qos-class", "qos_class", FlagKind::Str),
    FlagSpec::new("--keepalive-secs", "keepalive_secs", FlagKind::U64),
    FlagSpec::new("--max-idle-secs", "max_idle_secs", FlagKind::U64),
    FlagSpec::new("--reuse-key", "reuse_key", FlagKind::Str),
    FlagSpec::new("--via-hop", "via_hops", FlagKind::StrList),
    FlagSpec::new("--app", "owner_app", FlagKind::Str),
    FlagSpec::new("--owner-app", "owner_app", FlagKind::Str),
    FlagSpec::new("--reason", "reason", FlagKind::Str),
];

const CLOSE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "tunnel_id", FlagKind::Str),
    FlagSpec::new("--tunnel-id", "tunnel_id", FlagKind::Str),
    FlagSpec::new("--reason", "reason", FlagKind::Str),
];

const LIST_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--app", "owner_app", FlagKind::Str),
    FlagSpec::new("--owner-app", "owner_app", FlagKind::Str),
];

#[inline(never)]
pub(crate) fn parse_tunnel_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'tunnel' (open|close|list)",
        ));
    };
    match sub.as_str() {
        "open" => parse_rpc_table(
            "tunnel.open",
            rest,
            OPEN_SPECS,
            TableOpts {
                pos_key: Some("target"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "close" => parse_rpc_table(
            "tunnel.close",
            rest,
            CLOSE_SPECS,
            TableOpts {
                pos_key: Some("tunnel_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "list" => parse_rpc_table("tunnel.list", rest, LIST_SPECS, TableOpts::EMPTY),
        other => Err(unexpected_flag(other)),
    }
}
