//! Compact CLI parser for `flxctl sync send|recv|ack|status` (Wave 59 `sovereign.sync.v1`).

use flx_daemon::{MAX_SYNC_B64_LEN, MAX_SYNC_PAYLOAD_BYTES};

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{
    FlagKind, FlagSpec, TableOpts, parse_blob_rpc, parse_rpc_table, parse_table_value,
};

const SEND_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--topic", "topic", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--peer", "target_peer_id", FlagKind::Str),
    FlagSpec::new("--target-peer", "target_peer_id", FlagKind::Str),
    FlagSpec::new("--target-peer-id", "target_peer_id", FlagKind::Str),
    FlagSpec::new("--msg-id", "msg_id", FlagKind::Str),
    FlagSpec::new("--ttl", "ttl_sec", FlagKind::U64),
    FlagSpec::new("--ttl-sec", "ttl_sec", FlagKind::U64),
    FlagSpec::new("--require-online", "require_online", FlagKind::BoolOptTrue),
    FlagSpec::new("--ciphertext-file", "__blob_file", FlagKind::Str),
    FlagSpec::new("--stdin", "__blob_stdin", FlagKind::ConstBool(true)),
    FlagSpec::new("--ciphertext-b64", "__blob_inline", FlagKind::Str),
    FlagSpec::new("--raw", "__blob_raw", FlagKind::ConstBool(true)),
];

const RECV_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--topic", "topic", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--cursor", "cursor", FlagKind::U64),
    FlagSpec::new("--limit", "limit", FlagKind::U64),
    FlagSpec::new("--peer", "peer_id", FlagKind::Str),
    FlagSpec::new("--peer-id", "peer_id", FlagKind::Str),
];

const ACK_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--topic", "topic", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--up-to-seq", "up_to_seq", FlagKind::U64),
    FlagSpec::new("--msg-id", "msg_ids", FlagKind::StrList),
    FlagSpec::new("--msg-ids", "msg_ids", FlagKind::CsvList),
];

const STATUS_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--topic", "topic", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
];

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
