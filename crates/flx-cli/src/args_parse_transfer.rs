//! Compact CLI parser for `flxctl transfer offer|accept|chunk|status|list|cancel`
//! (Wave 63 `sovereign.transfer.v1` resumable chunked byte-stream transfer pipe).

use flx_daemon::{MAX_PIPE_CHUNK_B64_LEN, MAX_PIPE_CHUNK_BYTES};

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{
    FlagKind, FlagSpec, TableOpts, parse_blob_rpc, parse_rpc_table, parse_table_value,
};

const OFFER_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--transfer-id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--peer", "peer_id", FlagKind::Str),
    FlagSpec::new("--peer-id", "peer_id", FlagKind::Str),
    FlagSpec::new("--sender-peer", "sender_peer_id", FlagKind::Str),
    FlagSpec::new("--sender-peer-id", "sender_peer_id", FlagKind::Str),
    FlagSpec::new("--source", "source_path", FlagKind::Str),
    FlagSpec::new("--source-path", "source_path", FlagKind::Str),
    FlagSpec::new("--file-name", "file_name", FlagKind::Str),
    FlagSpec::new("--name", "file_name", FlagKind::Str),
    FlagSpec::new("--total-bytes", "total_bytes", FlagKind::U64),
    FlagSpec::new("--size", "total_bytes", FlagKind::U64),
    FlagSpec::new("--chunk-size", "chunk_size", FlagKind::U32),
    FlagSpec::new("--sha256", "file_sha256", FlagKind::Str),
    FlagSpec::new("--file-sha256", "file_sha256", FlagKind::Str),
    FlagSpec::new("--ttl", "ttl_secs", FlagKind::U64),
    FlagSpec::new("--ttl-secs", "ttl_secs", FlagKind::U64),
    FlagSpec::new("--expires-at-ms", "expires_at_ms", FlagKind::U64),
    FlagSpec::new("--circle-mac", "circle_mac", FlagKind::Str),
    FlagSpec::new("--qos", "qos_class", FlagKind::Str),
    FlagSpec::new("--qos-class", "qos_class", FlagKind::Str),
];

const ACCEPT_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--transfer-id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--dest-dir", "dest_dir", FlagKind::Str),
    FlagSpec::new("--dest", "dest_dir", FlagKind::Str),
    FlagSpec::new("--overwrite", "overwrite", FlagKind::BoolOptTrue),
    FlagSpec::new("--circle-mac", "circle_mac", FlagKind::Str),
];

const CHUNK_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--transfer-id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--index", "chunk_index", FlagKind::U32),
    FlagSpec::new("--chunk-index", "chunk_index", FlagKind::U32),
    FlagSpec::new("--offset", "offset", FlagKind::U64),
    FlagSpec::new("--data-file", "__blob_file", FlagKind::Str),
    FlagSpec::new("--stdin", "__blob_stdin", FlagKind::ConstBool(true)),
    FlagSpec::new("--data-b64", "__blob_inline", FlagKind::Str),
    FlagSpec::new("--raw", "__blob_raw", FlagKind::ConstBool(true)),
    FlagSpec::new("--sha256", "chunk_sha256", FlagKind::Str),
    FlagSpec::new("--chunk-sha256", "chunk_sha256", FlagKind::Str),
    FlagSpec::new("--circle-mac", "circle_mac", FlagKind::Str),
    FlagSpec::new("--sender-peer", "sender_peer_id", FlagKind::Str),
    FlagSpec::new("--sender-peer-id", "sender_peer_id", FlagKind::Str),
    FlagSpec::new("--expires-at-ms", "expires_at_ms", FlagKind::U64),
];

const STATUS_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--transfer-id", "transfer_id", FlagKind::Str),
];

const LIST_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--state", "state", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--limit", "limit", FlagKind::U64),
];

const CANCEL_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--transfer-id", "transfer_id", FlagKind::Str),
    FlagSpec::new("--reason", "reason", FlagKind::Str),
];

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
