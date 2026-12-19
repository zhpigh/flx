//! Compact CLI parser for `flxctl dns stats|flush|explain`
//! (Wave 73 anti-poisoning split-DNS cache & MagicDNS diagnostic control plane).

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_empty_rpc, parse_rpc_table};

const FLUSH_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--domain", "domain", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
];

const EXPLAIN_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--domain", "domain", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--answer-ip", "answer_ips", FlagKind::StrList),
];

const RESOLVE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--domain", "domain", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
];

#[inline(never)]
pub(crate) fn parse_dns_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'dns' (stats|flush|explain|resolve)",
        ));
    };
    match sub.as_str() {
        "stats" => parse_empty_rpc("dns.cache_stats", rest),
        "flush" => parse_rpc_table(
            "dns.flush_cache",
            rest,
            FLUSH_SPECS,
            TableOpts {
                pos_key: Some("domain"),
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "explain" => parse_rpc_table(
            "dns.explain_split",
            rest,
            EXPLAIN_SPECS,
            TableOpts {
                pos_key: Some("domain"),
                req_pos: true,
                req_keys: &[],
                default_actor: false,
            },
        ),
        "resolve" => parse_rpc_table(
            "dns.resolve",
            rest,
            RESOLVE_SPECS,
            TableOpts {
                pos_key: Some("domain"),
                req_pos: true,
                req_keys: &[],
                default_actor: false,
            },
        ),
        other => Err(unexpected_flag(other)),
    }
}
