//! Compact table-driven CLI parser for Wave 87A 5D routing rules & GeoIP/GeoSite:
//! `flxctl rules list|test|draft|geo-status|geo-update`.

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table};

const TEST_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--target", "target", FlagKind::Str),
    FlagSpec::new("--app", "app", FlagKind::Str),
    FlagSpec::new("--ancestor", "app_ancestors", FlagKind::StrList),
    FlagSpec::new("--port", "port", FlagKind::U16),
    FlagSpec::new("--path", "path", FlagKind::Str),
    FlagSpec::new("--node", "node_name", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
];

const DRAFT_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--prompt", "prompt", FlagKind::Str),
    FlagSpec::new("--outbound", "outbound", FlagKind::Str),
    FlagSpec::new("--note", "note", FlagKind::Str),
    FlagSpec::new("--executable-name", "executable_name", FlagKind::Str),
    FlagSpec::new(
        "--include-child-processes",
        "include_child_processes",
        FlagKind::Bool,
    ),
];

const GEO_STATUS_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--domain", "query_domain", FlagKind::Str),
    FlagSpec::new("--query-domain", "query_domain", FlagKind::Str),
    FlagSpec::new("--ip", "query_ip", FlagKind::Str),
    FlagSpec::new("--query-ip", "query_ip", FlagKind::Str),
];

const GEO_UPDATE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--url", "url", FlagKind::Str),
    FlagSpec::new("--sha256", "expected_sha256", FlagKind::Str),
    FlagSpec::new("--expected-sha256", "expected_sha256", FlagKind::Str),
    FlagSpec::new("--force", "force", FlagKind::BoolOptTrue),
    FlagSpec::new("--timeout-secs", "timeout_secs", FlagKind::U64),
];

#[inline(never)]
pub(crate) fn parse_rules_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'rules' (list|test|draft|geo-status|geo-update)",
        ));
    };
    match sub.as_str() {
        "list" => parse_empty_rpc("rules.list", rest),
        "test" => parse_rpc_table(
            "rules.test",
            rest,
            TEST_SPECS,
            TableOpts {
                pos_key: Some("target"),
                req_pos: true,
                req_keys: &[],
                default_actor: false,
            },
        ),
        "draft" => parse_rpc_table(
            "rules.draft",
            rest,
            DRAFT_SPECS,
            TableOpts {
                pos_key: Some("prompt"),
                req_pos: true,
                req_keys: &[],
                default_actor: false,
            },
        ),
        "geo-status" => parse_rpc_table(
            "rules.geosite_status",
            rest,
            GEO_STATUS_SPECS,
            TableOpts::EMPTY,
        ),
        "geo-update" => parse_rpc_table(
            "rules.geosite_update",
            rest,
            GEO_UPDATE_SPECS,
            TableOpts {
                pos_key: Some("url"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        other => Err(unexpected_flag(other)),
    }
}
