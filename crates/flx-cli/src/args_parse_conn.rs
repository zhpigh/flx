//! Compact CLI parser for `flxctl conn list|close|close-all|stats` (Wave 60).

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table};

const LIST_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--state", "state", FlagKind::Str),
    FlagSpec::new("--outbound", "outbound", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--rule-type", "rule_type", FlagKind::Str),
    FlagSpec::new("--query", "query", FlagKind::Str),
    FlagSpec::new("--limit", "limit", FlagKind::U64),
];

const CLOSE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "id", FlagKind::Str),
    FlagSpec::new("--conn-id", "id", FlagKind::Str),
    FlagSpec::new("--reason", "reason", FlagKind::Str),
];

const CLOSE_ALL_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--outbound", "outbound", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--rule-type", "rule_type", FlagKind::Str),
    FlagSpec::new("--reason", "reason", FlagKind::Str),
];

#[inline(never)]
pub(crate) fn parse_conn_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'conn' (list|close|close-all|stats)",
        ));
    };
    match sub.as_str() {
        "list" => parse_rpc_table("conn.list", rest, LIST_SPECS, TableOpts::EMPTY),
        "close" => parse_rpc_table(
            "conn.close",
            rest,
            CLOSE_SPECS,
            TableOpts {
                pos_key: Some("id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "close-all" | "close_all" => parse_rpc_table(
            "conn.close_all",
            rest,
            CLOSE_ALL_SPECS,
            TableOpts {
                default_actor: true,
                ..TableOpts::EMPTY
            },
        ),
        "stats" => parse_empty_rpc("conn.stats", rest),
        other => Err(unexpected_flag(other)),
    }
}
