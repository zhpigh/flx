//! Compact CLI parser for `flxctl sync send|recv|ack|status` (Wave 59 `sovereign.sync.v1`).

use flx_daemon::{MAX_SYNC_B64_LEN, MAX_SYNC_PAYLOAD_BYTES};

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{TableOpts, parse_blob_rpc, parse_rpc_table, parse_table_value};

const SEND_SPECS: &str = "--topic:s,--circle=circle_id:s,--circle-id:s,--peer=target_peer_id:s,--target-peer=target_peer_id:s,--target-peer-id:s,--msg-id:s,--ttl=ttl_sec:u,--ttl-sec:u,--require-online:B,--ciphertext-file=__blob_file:s,--stdin=__blob_stdin:T,--ciphertext-b64=__blob_inline:s,--raw=__blob_raw:T";

const RECV_SPECS: &str = "--topic:s,--circle=circle_id:s,--circle-id:s,--cursor:u,--limit:u,--peer=peer_id:s,--peer-id:s";

const ACK_SPECS: &str =
    "--topic:s,--circle=circle_id:s,--circle-id:s,--up-to-seq:u,--msg-id=msg_ids:L,--msg-ids:C";

const STATUS_SPECS: &str = "--topic:s,--circle=circle_id:s,--circle-id:s";

#[inline(never)]
pub(crate) fn parse_sync_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'sync' (send|recv|ack|status)",
        ));
    };
    match sub.as_str() {
        "send" => parse_blob_rpc(
            "sync.send",
            "ciphertext_b64",
            rest,
            SEND_SPECS,
            TableOpts {
                pos_key: Some("topic"),
                req_pos: true,
                req_keys: &["msg_id"],
                default_actor: true,
            },
            (MAX_SYNC_PAYLOAD_BYTES, MAX_SYNC_B64_LEN + 64, false),
        ),
        "recv" => parse_rpc_table(
            "sync.recv",
            rest,
            RECV_SPECS,
            TableOpts {
                pos_key: Some("topic"),
                req_pos: true,
                ..TableOpts::EMPTY
            },
        ),
        "ack" => {
            let params = parse_table_value(
                rest,
                ACK_SPECS,
                TableOpts {
                    pos_key: Some("topic"),
                    req_pos: true,
                    req_keys: &[],
                    default_actor: true,
                },
            )?;
            if params.get("up_to_seq").is_none() && params.get("msg_ids").is_none() {
                return Err(CliParseError::err(
                    "error: sync ack requires --up-to-seq <n> and/or --msg-id <id>",
                ));
            }
            Ok(Commands::Rpc {
                method: "sync.ack",
                params,
            })
        }
        "status" => parse_rpc_table(
            "sync.status",
            rest,
            STATUS_SPECS,
            TableOpts {
                pos_key: Some("topic"),
                ..TableOpts::EMPTY
            },
        ),
        other => Err(unexpected_flag(other)),
    }
}
