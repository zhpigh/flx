//! Compact table-driven CLI parser for Wave 87A 5D routing rules & GeoIP/GeoSite:
//! `flxctl rules list|test|draft|geo-status|geo-update`.

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{TableOpts, parse_empty_rpc, parse_rpc_table};

const TEST_SPECS: &str = "--target:s,--app:s,--ancestor=app_ancestors:L,--port:2,--path:s,--node=node_name:s,--circle=circle_id:s,--circle-id:s";

const DRAFT_SPECS: &str =
    "--prompt:s,--outbound:s,--note:s,--executable-name:s,--include-child-processes:b";

const GEO_STATUS_SPECS: &str =
    "--domain=query_domain:s,--query-domain:s,--ip=query_ip:s,--query-ip:s";

const GEO_UPDATE_SPECS: &str =
    "--url:s,--sha256=expected_sha256:s,--expected-sha256:s,--force:B,--timeout-secs:u";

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
