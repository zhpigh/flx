//! Compact CLI parser for `flxctl sync send|recv|ack|status` (Wave 59 `sovereign.sync.v1`).

use crate::args::{CliParseError, Commands, SyncCiphertextSource, SyncCommands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

#[inline(never)]
pub(crate) fn parse_sync_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'sync' (send|recv|ack|status)",
        ));
    };
    match sub.as_str() {
        "send" => parse_sync_send(rest),
        "recv" => parse_sync_recv(rest),
        "ack" => parse_sync_ack(rest),
        "status" => parse_sync_status(rest),
        other => Err(unexpected_flag(other)),
    }
}

fn parse_sync_send(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut topic: Option<String> = None;
    let mut circle_id: Option<String> = None;
    let mut target_peer_id: Option<String> = None;
    let mut msg_id: Option<String> = None;
    let mut ttl_sec: Option<u64> = None;
    let mut require_online = false;
    let mut raw_bytes = false;
    let mut file_src: Option<String> = None;
    let mut use_stdin = false;
    let mut inline_b64: Option<String> = None;
    let mut actor = "human".to_string();
    let mut actor_id = "cli".to_string();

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

    let topic = match topic {
        Some(t) => t,
        None if !pos.is_empty() => pos.remove(0),
        None => return Err(CliParseError::err("error: missing required --topic <slug>")),
    };
    no_extra_pos(&pos)?;
    let Some(msg_id) = msg_id else {
        return Err(CliParseError::err("error: missing required --msg-id <id>"));
    };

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

fn parse_sync_recv(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut topic: Option<String> = None;
    let mut circle_id: Option<String> = None;
    let mut cursor: Option<u64> = None;
    let mut limit: Option<u64> = None;
    let mut peer_id: Option<String> = None;

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--topic" => topic = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--cursor" => cursor = Some(cur.take_num::<u64>(f, v)?),
            "--limit" => limit = Some(cur.take_num::<u64>(f, v)?),
            "--peer" | "--peer-id" => peer_id = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let topic = match topic {
        Some(t) => t,
        None if !pos.is_empty() => pos.remove(0),
        None => return Err(CliParseError::err("error: missing required --topic <slug>")),
    };
    no_extra_pos(&pos)?;
    Ok(Commands::Sync(Box::new(SyncCommands::Recv {
        topic,
        circle_id,
        cursor,
        limit,
        peer_id,
    })))
}

fn parse_sync_ack(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut topic: Option<String> = None;
    let mut circle_id: Option<String> = None;
    let mut up_to_seq: Option<u64> = None;
    let mut msg_ids: Vec<String> = Vec::new();
    let mut actor = "human".to_string();
    let mut actor_id = "cli".to_string();

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--topic" => topic = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--up-to-seq" => up_to_seq = Some(cur.take_num::<u64>(f, v)?),
            "--msg-id" => msg_ids.push(cur.take_val(f, v)?),
            "--msg-ids" => {
                let raw = cur.take_val(f, v)?;
                for part in raw.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        msg_ids.push(trimmed.to_string());
                    }
                }
            }
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let topic = match topic {
        Some(t) => t,
        None if !pos.is_empty() => pos.remove(0),
        None => return Err(CliParseError::err("error: missing required --topic <slug>")),
    };
    no_extra_pos(&pos)?;
    if up_to_seq.is_none() && msg_ids.is_empty() {
        return Err(CliParseError::err(
            "error: sync ack requires --up-to-seq <n> and/or --msg-id <id>",
        ));
    }
    Ok(Commands::Sync(Box::new(SyncCommands::Ack {
        topic,
        circle_id,
        up_to_seq,
        msg_ids,
        actor,
        actor_id,
    })))
}

fn parse_sync_status(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut topic: Option<String> = None;
    let mut circle_id: Option<String> = None;

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--topic" => topic = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if topic.is_none() && !pos.is_empty() {
        topic = Some(pos.remove(0));
    }
    no_extra_pos(&pos)?;
    Ok(Commands::Sync(Box::new(SyncCommands::Status {
        topic,
        circle_id,
    })))
}
