//! Compact CLI parsers for Wave 74:
//! - `flxctl sub-schedule set|status|tick`
//! - `flxctl failover status|evaluate`

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_rpc_table};

const SUB_SET_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--sub-id", "sub_id", FlagKind::Str),
    FlagSpec::new("--id", "sub_id", FlagKind::Str),
    FlagSpec::new("--enabled", "enabled", FlagKind::Bool),
    FlagSpec::new("--interval-secs", "interval_secs", FlagKind::U64),
    FlagSpec::new("--interval", "interval_secs", FlagKind::U64),
];

const SUB_STATUS_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--sub-id", "sub_id", FlagKind::Str),
    FlagSpec::new("--id", "sub_id", FlagKind::Str),
];

const SUB_TICK_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--sub-id", "sub_id", FlagKind::Str),
    FlagSpec::new("--id", "sub_id", FlagKind::Str),
    FlagSpec::new("--now-ms", "now_ms", FlagKind::U64),
    FlagSpec::new("--force", "force", FlagKind::BoolOptTrue),
];

const FO_STATUS_SPECS: &[FlagSpec] = &[FlagSpec::new("--group", "group", FlagKind::Str)];

const FO_EVAL_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--group", "group", FlagKind::Str),
    FlagSpec::new(
        "--consecutive-failures",
        "consecutive_failures",
        FlagKind::U32,
    ),
    FlagSpec::new("--now-ms", "now_ms", FlagKind::U64),
    FlagSpec::new("--strict-hold", "strict_hold", FlagKind::BoolOptTrue),
    FlagSpec::new("--failure-threshold", "failure_threshold", FlagKind::U32),
    FlagSpec::new("--cooldown-ms", "cooldown_ms", FlagKind::U64),
];

#[inline(never)]
pub(crate) fn parse_sub_schedule_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'sub-schedule' (set|status|tick)",
        ));
    };
    match sub.as_str() {
        "set" => parse_rpc_table(
            "sub.schedule_set",
            rest,
            SUB_SET_SPECS,
            TableOpts {
                pos_key: Some("sub_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "status" => parse_rpc_table(
            "sub.schedule_status",
            rest,
            SUB_STATUS_SPECS,
            TableOpts {
                pos_key: Some("sub_id"),
                ..TableOpts::EMPTY
            },
        ),
        "tick" => parse_rpc_table(
            "sub.schedule_tick",
            rest,
            SUB_TICK_SPECS,
            TableOpts {
                pos_key: Some("sub_id"),
                default_actor: true,
                ..TableOpts::EMPTY
            },
        ),
        other => Err(unexpected_flag(other)),
    }
}

#[inline(never)]
pub(crate) fn parse_failover_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'failover' (status|evaluate)",
        ));
    };
    match sub.as_str() {
        "status" => parse_rpc_table(
            "health.failover_status",
            rest,
            FO_STATUS_SPECS,
            TableOpts {
                pos_key: Some("group"),
                ..TableOpts::EMPTY
            },
        ),
        "evaluate" => parse_rpc_table(
            "health.evaluate_failover",
            rest,
            FO_EVAL_SPECS,
            TableOpts {
                pos_key: Some("group"),
                default_actor: true,
                ..TableOpts::EMPTY
            },
        ),
        other => Err(unexpected_flag(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ss(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_sub_schedule_and_failover_cli_commands() {
        let Commands::Rpc { method, params } = parse_sub_schedule_command(&ss(&[
            "set",
            "my-sub",
            "--enabled",
            "true",
            "--interval-secs",
            "3600",
        ]))
        .unwrap() else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "sub.schedule_set");
        assert_eq!(params["sub_id"], "my-sub");
        assert_eq!(params["enabled"], true);
        assert_eq!(params["interval_secs"], 3600);

        let Commands::Rpc { method, params } = parse_sub_schedule_command(&ss(&[
            "tick", "--sub-id", "my-sub", "--now-ms", "9999", "--force",
        ]))
        .unwrap() else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "sub.schedule_tick");
        assert_eq!(params["force"], true);
        assert_eq!(params["now_ms"], 9999);

        let Commands::Rpc { method, params } = parse_failover_command(&ss(&[
            "evaluate",
            "pool-hk",
            "--consecutive-failures",
            "3",
            "--strict-hold",
        ]))
        .unwrap() else {
            panic!("expected Rpc");
        };
        assert_eq!(method, "health.evaluate_failover");
        assert_eq!(params["group"], "pool-hk");
        assert_eq!(params["consecutive_failures"], 3);
        assert_eq!(params["strict_hold"], true);
    }
}
