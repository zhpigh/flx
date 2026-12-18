//! Compact CLI parser for `flxctl transfer offer|accept|chunk|status|list|cancel`
//! (Wave 63 `sovereign.transfer.v1` resumable chunked byte-stream transfer pipe).

use std::fmt;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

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
    Offer {
        transfer_id: Option<String>,
        circle_id: Option<String>,
        peer_id: String,
        sender_peer_id: Option<String>,
        source_path: Option<String>,
        file_name: Option<String>,
        total_bytes: Option<u64>,
        chunk_size: Option<u32>,
        file_sha256: Option<String>,
        ttl_secs: Option<u64>,
        expires_at_ms: Option<u64>,
        circle_mac: Option<String>,
        qos_class: Option<String>,
        actor: String,
        actor_id: String,
    },
    Accept {
        transfer_id: String,
        dest_dir: String,
        overwrite: bool,
        circle_mac: Option<String>,
        actor: String,
        actor_id: String,
    },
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
    Status {
        transfer_id: Option<String>,
    },
    List {
        state: Option<String>,
        circle_id: Option<String>,
        limit: Option<u64>,
    },
    Cancel {
        transfer_id: String,
        reason: Option<String>,
        actor: String,
        actor_id: String,
    },
}

#[inline(never)]
pub(crate) fn parse_transfer_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'transfer' (offer|accept|chunk|status|list|cancel)",
        ));
    };
    match sub.as_str() {
        "offer" => parse_offer(rest),
        "accept" => parse_accept(rest),
        "chunk" => parse_chunk(rest),
        "status" => parse_status(rest),
        "list" => parse_list(rest),
        "cancel" => parse_cancel(rest),
        other => Err(unexpected_flag(other)),
    }
}

fn parse_offer(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut transfer_id, mut circle_id, mut peer_id, mut sender_peer_id) =
        (None, None, None, None);
    let (mut source_path, mut file_name, mut total_bytes, mut chunk_size) =
        (None, None, None, None);
    let (mut file_sha256, mut ttl_secs, mut expires_at_ms, mut circle_mac, mut qos_class) =
        (None, None, None, None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--transfer-id" => transfer_id = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--peer" | "--peer-id" => peer_id = Some(cur.take_val(f, v)?),
            "--sender-peer" | "--sender-peer-id" => sender_peer_id = Some(cur.take_val(f, v)?),
            "--source" | "--source-path" => source_path = Some(cur.take_val(f, v)?),
            "--file-name" | "--name" => file_name = Some(cur.take_val(f, v)?),
            "--total-bytes" | "--size" => total_bytes = Some(cur.take_num::<u64>(f, v)?),
            "--chunk-size" => chunk_size = Some(cur.take_num::<u32>(f, v)?),
            "--sha256" | "--file-sha256" => file_sha256 = Some(cur.take_val(f, v)?),
            "--ttl" | "--ttl-secs" => ttl_secs = Some(cur.take_num::<u64>(f, v)?),
            "--expires-at-ms" => expires_at_ms = Some(cur.take_num::<u64>(f, v)?),
            "--circle-mac" => circle_mac = Some(cur.take_val(f, v)?),
            "--qos" | "--qos-class" => qos_class = Some(cur.take_val(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    no_extra_pos(&pos)?;
    let Some(peer_id) = peer_id else {
        return Err(CliParseError::err(
            "error: missing required --peer <peer_id>",
        ));
    };
    Ok(Commands::Transfer(Box::new(TransferCommands::Offer {
        transfer_id,
        circle_id,
        peer_id,
        sender_peer_id,
        source_path,
        file_name,
        total_bytes,
        chunk_size,
        file_sha256,
        ttl_secs,
        expires_at_ms,
        circle_mac,
        qos_class,
        actor,
        actor_id,
    })))
}

fn parse_accept(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut transfer_id, mut dest_dir, mut overwrite, mut circle_mac) = (None, None, false, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--transfer-id" => transfer_id = Some(cur.take_val(f, v)?),
            "--dest-dir" | "--dest" => dest_dir = Some(cur.take_val(f, v)?),
            "--overwrite" => {
                overwrite = match v {
                    Some(_) => cur.take_bool(f, v)?,
                    None => true,
                };
            }
            "--circle-mac" => circle_mac = Some(cur.take_val(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let transfer_id = match transfer_id {
        Some(id) => id,
        None if !pos.is_empty() => pos.remove(0),
        None => return Err(CliParseError::err("error: missing required --id <id>")),
    };
    no_extra_pos(&pos)?;
    let Some(dest_dir) = dest_dir else {
        return Err(CliParseError::err(
            "error: missing required --dest-dir <path>",
        ));
    };
    Ok(Commands::Transfer(Box::new(TransferCommands::Accept {
        transfer_id,
        dest_dir,
        overwrite,
        circle_mac,
        actor,
        actor_id,
    })))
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
    let Some(transfer_id) = transfer_id else {
        return Err(CliParseError::err("error: missing required --id <id>"));
    };
    let Some(chunk_index) = chunk_index else {
        return Err(CliParseError::err("error: missing required --index <n>"));
    };
    let Some(offset) = offset else {
        return Err(CliParseError::err("error: missing required --offset <n>"));
    };
    let Some(circle_mac) = circle_mac else {
        return Err(CliParseError::err(
            "error: missing required --circle-mac <64-hex>",
        ));
    };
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

fn parse_status(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut transfer_id = None;
    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--transfer-id" => transfer_id = Some(cur.take_val(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if transfer_id.is_none() && !pos.is_empty() {
        transfer_id = Some(pos.remove(0));
    }
    no_extra_pos(&pos)?;
    Ok(Commands::Transfer(Box::new(TransferCommands::Status {
        transfer_id,
    })))
}

fn parse_list(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut state, mut circle_id, mut limit) = (None, None, None);
    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--state" => state = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--limit" => limit = Some(cur.take_num::<u64>(f, v)?),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    no_extra_pos(&pos)?;
    Ok(Commands::Transfer(Box::new(TransferCommands::List {
        state,
        circle_id,
        limit,
    })))
}

fn parse_cancel(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut transfer_id, mut reason) = (None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());
    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--transfer-id" => transfer_id = Some(cur.take_val(f, v)?),
            "--reason" => reason = Some(cur.take_val(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let transfer_id = match transfer_id {
        Some(id) => id,
        None if !pos.is_empty() => pos.remove(0),
        None => return Err(CliParseError::err("error: missing required --id <id>")),
    };
    no_extra_pos(&pos)?;
    Ok(Commands::Transfer(Box::new(TransferCommands::Cancel {
        transfer_id,
        reason,
        actor,
        actor_id,
    })))
}
