//! Compact CLI parser for `flxctl transfer offer|accept|chunk|status|list|cancel`
//! (Wave 63 `sovereign.transfer.v1` resumable chunked byte-stream transfer pipe).

use std::fmt;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_rpc_table, parse_table_value};

pub enum TransferDataSource {
    File(String),
    Stdin,
    Inline(String),
}

impl fmt::Debug for TransferDataSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Stdin => f.write_str("Stdin"),
            Self::Inline(_) => f.write_str("Inline([REDACTED])"),
        }
    }
}

#[derive(Debug)]
pub enum TransferCommands {
    Chunk {
        transfer_id: String,
        chunk_index: u32,
        offset: u64,
        data_source: TransferDataSource,
        raw_bytes: bool,
        chunk_sha256: Option<String>,
        circle_mac: String,
        sender_peer_id: Option<String>,
        expires_at_ms: Option<u64>,
        actor: String,
        actor_id: String,
    },
}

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
        "chunk" => parse_chunk(rest),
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

fn parse_chunk(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut transfer_id, mut chunk_index, mut offset) = (None, None, None);
    let (mut file_src, mut use_stdin, mut inline_b64, mut raw_bytes) = (None, false, None, false);
    let (mut chunk_sha256, mut circle_mac, mut sender_peer_id, mut expires_at_ms) =
        (None, None, None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--transfer-id" => transfer_id = Some(cur.take_val(f, v)?),
            "--index" | "--chunk-index" => chunk_index = Some(cur.take_num::<u32>(f, v)?),
            "--offset" => offset = Some(cur.take_num::<u64>(f, v)?),
            "--data-file" => file_src = Some(cur.take_val(f, v)?),
            "--stdin" => {
                if v.is_some() {
                    return Err(unexpected_flag(tok));
                }
                use_stdin = true;
            }
            "--data-b64" => inline_b64 = Some(cur.take_val(f, v)?),
            "--raw" => {
                if v.is_some() {
                    return Err(unexpected_flag(tok));
                }
                raw_bytes = true;
            }
            "--sha256" | "--chunk-sha256" => chunk_sha256 = Some(cur.take_val(f, v)?),
            "--circle-mac" => circle_mac = Some(cur.take_val(f, v)?),
            "--sender-peer" | "--sender-peer-id" => sender_peer_id = Some(cur.take_val(f, v)?),
            "--expires-at-ms" => expires_at_ms = Some(cur.take_num::<u64>(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    no_extra_pos(&pos)?;
    let transfer_id =
        transfer_id.ok_or_else(|| CliParseError::err("error: missing required --id <id>"))?;
    let chunk_index =
        chunk_index.ok_or_else(|| CliParseError::err("error: missing required --index <n>"))?;
    let offset =
        offset.ok_or_else(|| CliParseError::err("error: missing required --offset <n>"))?;
    let circle_mac = circle_mac
        .ok_or_else(|| CliParseError::err("error: missing required --circle-mac <64-hex>"))?;
    let src_count = usize::from(file_src.is_some())
        + usize::from(use_stdin)
        + usize::from(inline_b64.is_some());
    if src_count > 1 {
        return Err(CliParseError::err(
            "error: specify at most one of --data-file, --stdin, or --data-b64",
        ));
    }
    let data_source = if let Some(path) = file_src {
        TransferDataSource::File(path)
    } else if let Some(b64) = inline_b64 {
        if raw_bytes {
            return Err(CliParseError::err(
                "error: --raw cannot be combined with --data-b64",
            ));
        }
        TransferDataSource::Inline(b64)
    } else {
        TransferDataSource::Stdin
    };
    Ok(Commands::Transfer(Box::new(TransferCommands::Chunk {
        transfer_id,
        chunk_index,
        offset,
        data_source,
        raw_bytes,
        chunk_sha256,
        circle_mac,
        sender_peer_id,
        expires_at_ms,
        actor,
        actor_id,
    })))
}
