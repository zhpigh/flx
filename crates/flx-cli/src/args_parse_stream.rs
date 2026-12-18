//! Compact CLI parser for `flxctl stream open|send|recv|close|status|feedback`
//! (Wave 65 / Wave 71 `sovereign.stream.v1` 4-lane low-latency real-time stream pipe).

use std::fmt;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_rpc_table};

pub enum StreamPayloadSource {
    File(String),
    Stdin,
    Inline(String),
}

impl fmt::Debug for StreamPayloadSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Stdin => f.write_str("Stdin"),
            Self::Inline(_) => f.write_str("Inline([REDACTED])"),
        }
    }
}

#[derive(Debug)]
pub enum StreamCommands {
    Send {
        stream_id: String,
        lane: String,
        seq: u64,
        payload_source: StreamPayloadSource,
        raw_bytes: bool,
        circle_mac: Option<String>,
        sender_peer_id: Option<String>,
        max_age_ms: Option<u64>,
        expires_at_ms: Option<u64>,
        direction: Option<String>,
        actor: String,
        actor_id: String,
    },
}

const OPEN_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--peer", "peer_id", FlagKind::Str),
    FlagSpec::new("--peer-id", "peer_id", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--owner-app", "owner_app", FlagKind::Str),
    FlagSpec::new("--ttl", "ttl_secs", FlagKind::U64),
    FlagSpec::new("--ttl-secs", "ttl_secs", FlagKind::U64),
    FlagSpec::new("--expires-at-ms", "expires_at_ms", FlagKind::U64),
    FlagSpec::new("--require-online", "require_online", FlagKind::BoolOptTrue),
    FlagSpec::new("--transport-mode", "transport_mode", FlagKind::Str),
    FlagSpec::new("--fec-enabled", "fec_enabled", FlagKind::Bool),
];

const RECV_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--lane", "lane", FlagKind::Str),
    FlagSpec::new("--limit", "limit", FlagKind::U64),
];

const CLOSE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--reason", "reason", FlagKind::Str),
];

const STATUS_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--limit", "limit", FlagKind::U64),
];

const FEEDBACK_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--rtt-ms", "rtt_ms", FlagKind::U32),
    FlagSpec::new("--jitter-ms", "jitter_ms", FlagKind::U32),
    FlagSpec::new("--loss-rate-bps", "loss_rate_bps", FlagKind::U16),
    FlagSpec::new("--acked-bytes", "acked_bytes", FlagKind::U64),
    FlagSpec::new("--window-ms", "window_ms", FlagKind::U32),
    FlagSpec::new("--probed-path", "probed_path", FlagKind::Str),
    FlagSpec::new("--path", "probed_path", FlagKind::Str),
    FlagSpec::new("--lan-available", "lan_available", FlagKind::Bool),
    FlagSpec::new("--p2p-available", "p2p_available", FlagKind::Bool),
];

#[inline(never)]
pub(crate) fn parse_stream_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'stream' (open|send|recv|close|status|feedback)",
        ));
    };
    match sub.as_str() {
        "open" => parse_rpc_table(
            "stream.open",
            rest,
            OPEN_SPECS,
            TableOpts {
                pos_key: Some("peer_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "send" => parse_send(rest),
        "recv" => parse_rpc_table(
            "stream.recv",
            rest,
            RECV_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                req_pos: true,
                ..TableOpts::EMPTY
            },
        ),
        "close" => parse_rpc_table(
            "stream.close",
            rest,
            CLOSE_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "status" => parse_rpc_table(
            "stream.status",
            rest,
            STATUS_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                ..TableOpts::EMPTY
            },
        ),
        "feedback" => parse_rpc_table(
            "stream.feedback",
            rest,
            FEEDBACK_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                req_pos: true,
                req_keys: &["rtt_ms", "loss_rate_bps"],
                default_actor: true,
            },
        ),
        "fec-encode" => crate::args_parse_stream_w73::parse_fec_encode(rest),
        "fec-recover" => crate::args_parse_stream_w73::parse_fec_recover(rest),
        "probe" => crate::args_parse_stream_w73::parse_probe(rest),
        other => Err(unexpected_flag(other)),
    }
}

fn parse_send(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut stream_id, mut lane, mut seq) = (None, None, None);
    let (mut file_src, mut use_stdin, mut inline_b64, mut raw_bytes) = (None, false, None, false);
    let (mut circle_mac, mut sender_peer_id, mut max_age_ms, mut expires_at_ms, mut direction) =
        (None, None, None, None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--stream-id" => stream_id = Some(cur.take_val(f, v)?),
            "--lane" => lane = Some(cur.take_val(f, v)?),
            "--seq" => seq = Some(cur.take_num::<u64>(f, v)?),
            "--payload-file" => file_src = Some(cur.take_val(f, v)?),
            "--stdin" => {
                if v.is_some() {
                    return Err(unexpected_flag(tok));
                }
                use_stdin = true;
            }
            "--payload-b64" => inline_b64 = Some(cur.take_val(f, v)?),
            "--raw" => {
                if v.is_some() {
                    return Err(unexpected_flag(tok));
                }
                raw_bytes = true;
            }
            "--circle-mac" => circle_mac = Some(cur.take_val(f, v)?),
            "--sender-peer" | "--sender-peer-id" => sender_peer_id = Some(cur.take_val(f, v)?),
            "--max-age-ms" => max_age_ms = Some(cur.take_num::<u64>(f, v)?),
            "--expires-at-ms" => expires_at_ms = Some(cur.take_num::<u64>(f, v)?),
            "--direction" => direction = Some(cur.take_val(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let stream_id = stream_id
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required --id <stream_id>"))?;
    no_extra_pos(&pos)?;
    let lane = lane.ok_or_else(|| CliParseError::err("error: missing required --lane <lane>"))?;
    let seq = seq.ok_or_else(|| CliParseError::err("error: missing required --seq <u64>"))?;
    let src_count = usize::from(file_src.is_some())
        + usize::from(use_stdin)
        + usize::from(inline_b64.is_some());
    if src_count > 1 {
        return Err(CliParseError::err(
            "error: specify at most one of --payload-file, --stdin, or --payload-b64",
        ));
    }
    let payload_source = if let Some(path) = file_src {
        StreamPayloadSource::File(path)
    } else if let Some(b64) = inline_b64 {
        if raw_bytes {
            return Err(CliParseError::err(
                "error: --raw cannot be combined with --payload-b64",
            ));
        }
        StreamPayloadSource::Inline(b64)
    } else {
        StreamPayloadSource::Stdin
    };
    Ok(Commands::Stream(Box::new(StreamCommands::Send {
        stream_id,
        lane,
        seq,
        payload_source,
        raw_bytes,
        circle_mac,
        sender_peer_id,
        max_age_ms,
        expires_at_ms,
        direction,
        actor,
        actor_id,
    })))
}
