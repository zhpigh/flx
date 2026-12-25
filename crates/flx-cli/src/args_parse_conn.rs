//! Compact CLI parser for `flxctl conn list|close|close-all|stats` (Wave 60).

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{TableOpts, parse_empty_rpc, parse_rpc_table};

const LIST_SPECS: &str =
    "--state:s,--outbound:s,--circle=circle_id:s,--circle-id:s,--rule-type:s,--query:s,--limit:u";

const CLOSE_SPECS: &str = "--id:s,--conn-id=id:s,--reason:s";

const CLOSE_ALL_SPECS: &str =
    "--outbound:s,--circle=circle_id:s,--circle-id:s,--rule-type:s,--reason:s";

const TIMELINE_SPECS: &str = "--group-by:s,--filter:s,--limit:u";

const DIAGNOSE_SPECS: &str =
    "--id:s,--conn-id=id:s,--host:s,--process=process_name:s,--process-name:s";

const QUICK_RULE_SPECS: &str = "--match-kind:s,--kind=match_kind:s,--pattern:s,--action:s,--outbound:s,--include-child-processes:B,--include-children=include_child_processes:B";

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
