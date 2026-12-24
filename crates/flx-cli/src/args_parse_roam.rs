//! Compact CLI parser for `flxctl roam [trigger|status]` and `flxctl network roam|status` (Wave 60).

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table};

const TRIGGER_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--reason", "reason", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--close-stale-conns", "close_stale_conns", FlagKind::Bool),
    FlagSpec::new(
        "--no-close-stale-conns",
        "close_stale_conns",
        FlagKind::ConstBool(false),
    ),
    FlagSpec::new("--probe-timeout-ms", "probe_timeout_ms", FlagKind::U64),
];

#[inline(never)]
pub(crate) fn parse_roam_command(args: &[String]) -> Result<Commands, CliParseError> {
    match args.split_first() {
        Some((sub, rest)) if sub == "status" => parse_empty_rpc("network.roam_status", rest),
        Some((sub, rest)) if sub == "trigger" => parse_roam_trigger(rest),
        _ => parse_roam_trigger(args),
    }
}

#[inline(never)]
pub(crate) fn parse_network_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'network' (roam|status)",
        ));
    };
    match sub.as_str() {
        "roam" => parse_roam_trigger(rest),
        "status" | "roam-status" | "roam_status" => parse_empty_rpc("network.roam_status", rest),
        other => Err(unexpected_flag(other)),
    }
}

fn parse_roam_trigger(args: &[String]) -> Result<Commands, CliParseError> {
    parse_rpc_table(
        "network.roam",
        args,
        TRIGGER_SPECS,
        TableOpts {
            default_actor: true,
            ..TableOpts::EMPTY
        },
    )
}
