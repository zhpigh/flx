//! Compact CLI parser for `flxctl stream open|send|recv|close|status|feedback`
//! (Wave 65 / Wave 71 `sovereign.stream.v1` 4-lane low-latency real-time stream pipe).

use std::fmt;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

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
    Open {
        peer_id: String,
        circle_id: Option<String>,
        stream_id: Option<String>,
        owner_app: Option<String>,
        ttl_secs: Option<u64>,
        expires_at_ms: Option<u64>,
        require_online: Option<bool>,
        transport_mode: Option<String>,
        fec_enabled: Option<bool>,
        actor: String,
        actor_id: String,
    },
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
    Recv {
        stream_id: String,
        lane: Option<String>,
        limit: Option<u64>,
    },
    Close {
        stream_id: String,
        reason: Option<String>,
        actor: String,
        actor_id: String,
    },
    Status {
        stream_id: Option<String>,
        circle_id: Option<String>,
        limit: Option<u64>,
    },
    Feedback {
        stream_id: String,
        rtt_ms: u32,
        jitter_ms: Option<u32>,
        loss_rate_bps: u16,
        acked_bytes: Option<u64>,
        window_ms: Option<u32>,
        probed_path: Option<String>,
        lan_available: Option<bool>,
        p2p_available: Option<bool>,
        actor: String,
        actor_id: String,
    },
    Rpc {
        method: &'static str,
        params: serde_json::Value,
    },
}

fn resolve_stream_id(
    stream_id: Option<String>,
    pos: &mut Vec<String>,
) -> Result<String, CliParseError> {
    let sid = stream_id
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required --id <stream_id>"))?;
    no_extra_pos(pos)?;
    Ok(sid)
}

#[inline(never)]
pub(crate) fn parse_stream_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'stream' (open|send|recv|close|status|feedback)",
        ));
    };
    match sub.as_str() {
        "open" => parse_open(rest),
        "send" => parse_send(rest),
        "recv" => parse_recv(rest),
        "close" => parse_close(rest),
        "status" => parse_status(rest),
        "feedback" => parse_feedback(rest),
        "fec-encode" => crate::args_parse_stream_w73::parse_fec_encode(rest),
        "fec-recover" => crate::args_parse_stream_w73::parse_fec_recover(rest),
        "probe" => crate::args_parse_stream_w73::parse_probe(rest),
        other => Err(unexpected_flag(other)),
    }
}

fn parse_open(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut peer_id, mut circle_id, mut stream_id, mut owner_app) = (None, None, None, None);
    let (mut ttl_secs, mut expires_at_ms, mut require_online, mut transport_mode, mut fec_enabled) =
        (None, None, None, None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--peer" | "--peer-id" => peer_id = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--id" | "--stream-id" => stream_id = Some(cur.take_val(f, v)?),
            "--owner-app" => owner_app = Some(cur.take_val(f, v)?),
            "--ttl" | "--ttl-secs" => ttl_secs = Some(cur.take_num::<u64>(f, v)?),
            "--expires-at-ms" => expires_at_ms = Some(cur.take_num::<u64>(f, v)?),
            "--require-online" => {
                require_online = Some(match v {
                    Some(_) => cur.take_bool(f, v)?,
                    None => true,
                });
            }
            "--transport-mode" => transport_mode = Some(cur.take_val(f, v)?),
            "--fec-enabled" => fec_enabled = Some(cur.take_bool(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let peer_id = match peer_id {
        Some(p) => p,
        None if !pos.is_empty() => pos.remove(0),
        None => return Err(CliParseError::err("error: missing required --peer <id>")),
    };
    no_extra_pos(&pos)?;
    Ok(Commands::Stream(Box::new(StreamCommands::Open {
        peer_id,
        circle_id,
        stream_id,
        owner_app,
        ttl_secs,
        expires_at_ms,
        require_online,
        transport_mode,
        fec_enabled,
        actor,
        actor_id,
    })))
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
    let stream_id = resolve_stream_id(stream_id, &mut pos)?;
    let Some(lane) = lane else {
        return Err(CliParseError::err("error: missing required --lane <lane>"));
    };
    let Some(seq) = seq else {
        return Err(CliParseError::err("error: missing required --seq <u64>"));
    };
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

fn parse_recv(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut stream_id, mut lane, mut limit) = (None, None, None);

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--stream-id" => stream_id = Some(cur.take_val(f, v)?),
            "--lane" => lane = Some(cur.take_val(f, v)?),
            "--limit" => limit = Some(cur.take_num::<u64>(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let stream_id = resolve_stream_id(stream_id, &mut pos)?;
    Ok(Commands::Stream(Box::new(StreamCommands::Recv {
        stream_id,
        lane,
        limit,
    })))
}

fn parse_close(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut stream_id, mut reason) = (None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--stream-id" => stream_id = Some(cur.take_val(f, v)?),
            "--reason" => reason = Some(cur.take_val(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let stream_id = resolve_stream_id(stream_id, &mut pos)?;
    Ok(Commands::Stream(Box::new(StreamCommands::Close {
        stream_id,
        reason,
        actor,
        actor_id,
    })))
}

fn parse_status(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut stream_id, mut circle_id, mut limit) = (None, None, None);

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--stream-id" => stream_id = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--limit" => limit = Some(cur.take_num::<u64>(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if stream_id.is_none() && !pos.is_empty() {
        stream_id = Some(pos.remove(0));
    }
    no_extra_pos(&pos)?;
    Ok(Commands::Stream(Box::new(StreamCommands::Status {
        stream_id,
        circle_id,
        limit,
    })))
}

fn parse_feedback(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut stream_id, mut rtt_ms, mut jitter_ms, mut loss_rate_bps) = (None, None, None, None);
    let (mut acked_bytes, mut window_ms, mut probed_path) = (None, None, None);
    let (mut lan_available, mut p2p_available) = (None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());
    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--stream-id" => stream_id = Some(cur.take_val(f, v)?),
            "--rtt-ms" => rtt_ms = Some(cur.take_num::<u32>(f, v)?),
            "--jitter-ms" => jitter_ms = Some(cur.take_num::<u32>(f, v)?),
            "--loss-rate-bps" => loss_rate_bps = Some(cur.take_num::<u16>(f, v)?),
            "--acked-bytes" => acked_bytes = Some(cur.take_num::<u64>(f, v)?),
            "--window-ms" => window_ms = Some(cur.take_num::<u32>(f, v)?),
            "--probed-path" | "--path" => probed_path = Some(cur.take_val(f, v)?),
            "--lan-available" => lan_available = Some(cur.take_bool(f, v)?),
            "--p2p-available" => p2p_available = Some(cur.take_bool(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let stream_id = resolve_stream_id(stream_id, &mut pos)?;
    let rtt_ms =
        rtt_ms.ok_or_else(|| CliParseError::err("error: missing required --rtt-ms <u32>"))?;
    let loss_rate_bps = loss_rate_bps
        .ok_or_else(|| CliParseError::err("error: missing required --loss-rate-bps <0..=10000>"))?;
    Ok(Commands::Stream(Box::new(StreamCommands::Feedback {
        stream_id,
        rtt_ms,
        jitter_ms,
        loss_rate_bps,
        acked_bytes,
        window_ms,
        probed_path,
        lan_available,
        p2p_available,
        actor,
        actor_id,
    })))
}
