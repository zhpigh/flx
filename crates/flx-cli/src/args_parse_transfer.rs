//! Compact CLI parser for `flxctl transfer offer|accept|chunk|status|list|cancel`
//! (Wave 63 `sovereign.transfer.v1` resumable chunked byte-stream transfer pipe).

use flx_daemon::{MAX_PIPE_CHUNK_B64_LEN, MAX_PIPE_CHUNK_BYTES};

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{TableOpts, parse_blob_rpc, parse_rpc_table, parse_table_value};

const OFFER_SPECS: &str = "--id=transfer_id:s,--transfer-id:s,--circle=circle_id:s,--circle-id:s,--peer=peer_id:s,--peer-id:s,--sender-peer=sender_peer_id:s,--sender-peer-id:s,--source=source_path:s,--source-path:s,--file-name:s,--name=file_name:s,--total-bytes:u,--size=total_bytes:u,--chunk-size:3,--sha256=file_sha256:s,--file-sha256:s,--ttl=ttl_secs:u,--ttl-secs:u,--expires-at-ms:u,--circle-mac:s,--qos=qos_class:s,--qos-class:s";

const ACCEPT_SPECS: &str = "--id=transfer_id:s,--transfer-id:s,--dest-dir:s,--dest=dest_dir:s,--overwrite:B,--circle-mac:s";

const CHUNK_SPECS: &str = "--id=transfer_id:s,--transfer-id:s,--index=chunk_index:3,--chunk-index:3,--offset:u,--data-file=__blob_file:s,--stdin=__blob_stdin:T,--data-b64=__blob_inline:s,--raw=__blob_raw:T,--sha256=chunk_sha256:s,--chunk-sha256:s,--circle-mac:s,--sender-peer=sender_peer_id:s,--sender-peer-id:s,--expires-at-ms:u";

const STATUS_SPECS: &str = "--id=transfer_id:s,--transfer-id:s";

const LIST_SPECS: &str = "--state:s,--circle=circle_id:s,--circle-id:s,--limit:u";

const CANCEL_SPECS: &str = "--id=transfer_id:s,--transfer-id:s,--reason:s";

#[inline(never)]
pub(crate) fn parse_transfer_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'transfer' (offer|accept|chunk|status|list|cancel)",
        ));
    };
    match sub.as_str() {
        "offer" => parse_rpc_table(
            "transfer.offer",
            rest,
            OFFER_SPECS,
            TableOpts {
                pos_key: None,
                req_pos: false,
                req_keys: &["peer_id"],
                default_actor: true,
            },
        ),
        "accept" => {
            let mut params = parse_table_value(
                rest,
                ACCEPT_SPECS,
                TableOpts {
                    pos_key: Some("transfer_id"),
                    req_pos: true,
                    req_keys: &["dest_dir"],
                    default_actor: true,
                },
            )?;
            if let Some(m) = params.as_object_mut() {
                m.entry("overwrite".to_string())
                    .or_insert(serde_json::Value::Bool(false));
            }
            Ok(Commands::Rpc {
                method: "transfer.accept",
                params,
            })
        }
        "chunk" => parse_blob_rpc(
            "transfer.chunk",
            "data_b64",
            rest,
            CHUNK_SPECS,
            TableOpts {
                pos_key: None,
                req_pos: false,
                req_keys: &["transfer_id", "chunk_index", "offset", "circle_mac"],
                default_actor: true,
            },
            (
                MAX_PIPE_CHUNK_BYTES as usize,
                MAX_PIPE_CHUNK_B64_LEN + 64,
                true,
            ),
        ),
        "status" => parse_rpc_table(
            "transfer.status",
            rest,
            STATUS_SPECS,
            TableOpts {
                pos_key: Some("transfer_id"),
                ..TableOpts::EMPTY
            },
        ),
        "list" => parse_rpc_table("transfer.list", rest, LIST_SPECS, TableOpts::EMPTY),
        "cancel" => parse_rpc_table(
            "transfer.cancel",
            rest,
            CANCEL_SPECS,
            TableOpts {
                pos_key: Some("transfer_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        other => Err(unexpected_flag(other)),
    }
}
