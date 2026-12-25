//! Compact CLI parser for `flxctl tunnel open|close|list` (Wave 55 `flx-link-core`).

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{TableOpts, parse_rpc_table};

const OPEN_SPECS: &str = "--target:s,--ttl=ttl_secs:u,--ttl-secs:u,--via:s,--qos=qos_class:s,--qos-class:s,--keepalive-secs:u,--max-idle-secs:u,--reuse-key:s,--via-hop=via_hops:L,--app=owner_app:s,--owner-app:s,--reason:s";

const CLOSE_SPECS: &str = "--id=tunnel_id:s,--tunnel-id:s,--reason:s";

const LIST_SPECS: &str = "--app=owner_app:s,--owner-app:s";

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
