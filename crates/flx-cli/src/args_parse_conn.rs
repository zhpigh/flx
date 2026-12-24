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

const TIMELINE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--group-by", "group_by", FlagKind::Str),
    FlagSpec::new("--filter", "filter", FlagKind::Str),
    FlagSpec::new("--limit", "limit", FlagKind::U64),
];

const DIAGNOSE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "id", FlagKind::Str),
    FlagSpec::new("--conn-id", "id", FlagKind::Str),
    FlagSpec::new("--host", "host", FlagKind::Str),
    FlagSpec::new("--process", "process_name", FlagKind::Str),
    FlagSpec::new("--process-name", "process_name", FlagKind::Str),
];

const QUICK_RULE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--match-kind", "match_kind", FlagKind::Str),
    FlagSpec::new("--kind", "match_kind", FlagKind::Str),
    FlagSpec::new("--pattern", "pattern", FlagKind::Str),
    FlagSpec::new("--action", "action", FlagKind::Str),
    FlagSpec::new("--outbound", "outbound", FlagKind::Str),
    FlagSpec::new(
        "--include-child-processes",
        "include_child_processes",
        FlagKind::BoolOptTrue,
    ),
    FlagSpec::new(
        "--include-children",
        "include_child_processes",
        FlagKind::BoolOptTrue,
    ),
];

#[inline(never)]
pub(crate) fn parse_conn_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'conn' (list|close|close-all|stats|timeline|diagnose|quick-rule)",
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
        "timeline" => parse_rpc_table("conn.timeline", rest, TIMELINE_SPECS, TableOpts::EMPTY),
        "diagnose" => parse_rpc_table(
            "conn.diagnose",
            rest,
            DIAGNOSE_SPECS,
            TableOpts {
                pos_key: Some("host"),
                req_pos: false,
                req_keys: &[],
                default_actor: false,
            },
        ),
        "quick-rule" | "quick_rule" => parse_rpc_table(
            "conn.quick_rule",
            rest,
            QUICK_RULE_SPECS,
            TableOpts {
                pos_key: None,
                req_pos: false,
                req_keys: &["match_kind", "pattern", "action"],
                default_actor: true,
            },
        ),
        other => Err(unexpected_flag(other)),
    }
}
