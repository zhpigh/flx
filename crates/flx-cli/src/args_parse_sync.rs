//! Compact CLI parser for `flxctl sync send|recv|ack|status` (Wave 59 `sovereign.sync.v1`).

use crate::args::{CliParseError, Commands, SyncCiphertextSource, SyncCommands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_rpc_table, parse_table_value};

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
        "send" => parse_sync_send(rest),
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

fn parse_sync_send(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut topic, mut circle_id, mut target_peer_id, mut msg_id) = (None, None, None, None);
    let (mut ttl_sec, mut require_online, mut raw_bytes) = (None, false, false);
    let (mut file_src, mut use_stdin, mut inline_b64) = (None, false, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--topic" => topic = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--peer" | "--target-peer" | "--target-peer-id" => {
                target_peer_id = Some(cur.take_val(f, v)?);
            }
            "--msg-id" => msg_id = Some(cur.take_val(f, v)?),
            "--ttl" | "--ttl-sec" => ttl_sec = Some(cur.take_num::<u64>(f, v)?),
            "--require-online" => {
                require_online = match v {
                    Some(_) => cur.take_bool(f, v)?,
                    None => true,
                };
            }
            "--ciphertext-file" => file_src = Some(cur.take_val(f, v)?),
            "--stdin" => {
                if v.is_some() {
                    return Err(unexpected_flag(tok));
                }
                use_stdin = true;
            }
            "--ciphertext-b64" => inline_b64 = Some(cur.take_val(f, v)?),
            "--raw" => {
                if v.is_some() {
                    return Err(unexpected_flag(tok));
                }
                raw_bytes = true;
            }
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let topic = topic
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required --topic <slug>"))?;
    no_extra_pos(&pos)?;
    let msg_id =
        msg_id.ok_or_else(|| CliParseError::err("error: missing required --msg-id <id>"))?;
    let src_count = usize::from(file_src.is_some())
        + usize::from(use_stdin)
        + usize::from(inline_b64.is_some());
    if src_count > 1 {
        return Err(CliParseError::err(
            "error: specify at most one of --ciphertext-file, --stdin, or --ciphertext-b64",
        ));
    }
    let ciphertext_source = if let Some(path) = file_src {
        SyncCiphertextSource::File(path)
    } else if let Some(b64) = inline_b64 {
        if raw_bytes {
            return Err(CliParseError::err(
                "error: --raw cannot be combined with --ciphertext-b64",
            ));
        }
        SyncCiphertextSource::Inline(b64)
    } else {
        SyncCiphertextSource::Stdin
    };
    Ok(Commands::Sync(Box::new(SyncCommands::Send {
        topic,
        circle_id,
        target_peer_id,
        msg_id,
        ciphertext_source,
        raw_bytes,
        ttl_sec,
        require_online,
        actor,
        actor_id,
    })))
}
