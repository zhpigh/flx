//! Compact CLI parsers for Wave 73 `flxctl stream fec-encode|fec-recover|probe`.

use flx_core::cjson as json;
use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};
use crate::args_parse_stream::StreamCommands;

fn resolve_id(stream_id: Option<String>, pos: &mut Vec<String>) -> Result<String, CliParseError> {
    let sid = stream_id
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required --id <stream_id>"))?;
    no_extra_pos(pos)?;
    Ok(sid)
}

pub(crate) fn parse_fec_encode(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut stream_id = None;
    let mut frames: Vec<Value> = Vec::new();
    let (mut block_id, mut parity_shards, mut redundancy_bps) = (None, None, None);
    let (mut sender_peer_id, mut max_age_ms, mut expires_at_ms) = (None, None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--stream-id" => stream_id = Some(cur.take_val(f, v)?),
            "--frame-b64" => frames.push(Value::String(cur.take_val(f, v)?)),
            "--block-id" => block_id = Some(cur.take_num::<u64>(f, v)?),
            "--parity-shards" => parity_shards = Some(cur.take_num::<u8>(f, v)?),
            "--redundancy-bps" => redundancy_bps = Some(cur.take_num::<u16>(f, v)?),
            "--sender-peer" | "--sender-peer-id" => sender_peer_id = Some(cur.take_val(f, v)?),
            "--max-age-ms" => max_age_ms = Some(cur.take_num::<u64>(f, v)?),
            "--expires-at-ms" => expires_at_ms = Some(cur.take_num::<u64>(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let stream_id = resolve_id(stream_id, &mut pos)?;
    if frames.is_empty() {
        return Err(CliParseError::err(
            "error: missing required --frame-b64 <base64>",
        ));
    }
    let mut pairs: Vec<(&str, Value)> = vec![
        ("stream_id", Value::String(stream_id)),
        ("frames_b64", Value::Array(frames)),
        ("actor_kind", Value::String(actor)),
        ("actor_id", Value::String(actor_id)),
    ];
    if let Some(bid) = block_id {
        pairs.push(("block_id", Value::from(bid)));
    }
    if let Some(m) = parity_shards {
        pairs.push(("parity_shards", Value::from(m)));
    }
    if let Some(bps) = redundancy_bps {
        pairs.push(("redundancy_bps", Value::from(bps)));
    }
    if let Some(sp) = sender_peer_id {
        pairs.push(("sender_peer_id", Value::String(sp)));
    }
    if let Some(age) = max_age_ms {
        pairs.push(("max_age_ms", Value::from(age)));
    }
    if let Some(exp) = expires_at_ms {
        pairs.push(("expires_at_ms", Value::from(exp)));
    }
    Ok(Commands::Stream(Box::new(StreamCommands::Rpc {
        method: "stream.fec_encode",
        params: flx_core::json_obj(&mut pairs),
    })))
}

pub(crate) fn parse_fec_recover(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut stream_id, mut block_id, mut data_shards, mut parity_shards) =
        (None, None, None, None);
    let mut shards: Vec<Value> = Vec::new();
    let (mut sender_peer_id, mut direction, mut expires_at_ms, mut max_age_ms) =
        (None, None, None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--stream-id" => stream_id = Some(cur.take_val(f, v)?),
            "--block-id" => block_id = Some(cur.take_num::<u64>(f, v)?),
            "--data-shards" => data_shards = Some(cur.take_num::<u8>(f, v)?),
            "--parity-shards" => parity_shards = Some(cur.take_num::<u8>(f, v)?),
            "--shard" => {
                let raw = cur.take_val(f, v)?;
                let mut parts = raw.splitn(3, ':');
                let idx_s = parts.next().unwrap_or("");
                let b64 = parts.next().unwrap_or("");
                let mac = parts.next().unwrap_or("");
                let idx: u64 = idx_s.parse().map_err(|_| {
                    CliParseError::err(
                        "error: --shard must be <index>:<payload_b64>:<circle_mac_hex>",
                    )
                })?;
                if b64.is_empty() || mac.is_empty() {
                    return Err(CliParseError::err(
                        "error: --shard must be <index>:<payload_b64>:<circle_mac_hex>",
                    ));
                }
                shards.push(json!({
                    "shard_index": idx,
                    "payload_b64": b64,
                    "circle_mac": mac,
                }));
            }
            "--sender-peer" | "--sender-peer-id" => sender_peer_id = Some(cur.take_val(f, v)?),
            "--direction" => direction = Some(cur.take_val(f, v)?),
            "--expires-at-ms" => expires_at_ms = Some(cur.take_num::<u64>(f, v)?),
            "--max-age-ms" => max_age_ms = Some(cur.take_num::<u64>(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let stream_id = resolve_id(stream_id, &mut pos)?;
    let block_id =
        block_id.ok_or_else(|| CliParseError::err("error: missing required --block-id <u64>"))?;
    let data_shards = data_shards
        .ok_or_else(|| CliParseError::err("error: missing required --data-shards <1..=16>"))?;
    let parity_shards = parity_shards
        .ok_or_else(|| CliParseError::err("error: missing required --parity-shards <0..=8>"))?;
    if shards.is_empty() {
        return Err(CliParseError::err(
            "error: missing required --shard <index>:<payload_b64>:<circle_mac>",
        ));
    }
    let mut pairs: Vec<(&str, Value)> = vec![
        ("stream_id", Value::String(stream_id)),
        ("block_id", Value::from(block_id)),
        ("data_shards", Value::from(data_shards)),
        ("parity_shards", Value::from(parity_shards)),
        ("shards", Value::Array(shards)),
        ("actor_kind", Value::String(actor)),
        ("actor_id", Value::String(actor_id)),
    ];
    if let Some(sp) = sender_peer_id {
        pairs.push(("sender_peer_id", Value::String(sp)));
    }
    if let Some(dir) = direction {
        pairs.push(("direction", Value::String(dir)));
    }
    if let Some(exp) = expires_at_ms {
        pairs.push(("expires_at_ms", Value::from(exp)));
    }
    if let Some(age) = max_age_ms {
        pairs.push(("max_age_ms", Value::from(age)));
    }
    Ok(Commands::Stream(Box::new(StreamCommands::Rpc {
        method: "stream.fec_recover",
        params: flx_core::json_obj(&mut pairs),
    })))
}

pub(crate) fn parse_probe(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut stream_id, mut target, mut count, mut timeout_ms) = (None, None, None, None);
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
            "--target" => target = Some(cur.take_val(f, v)?),
            "--count" => count = Some(cur.take_num::<u64>(f, v)?),
            "--timeout-ms" => timeout_ms = Some(cur.take_num::<u64>(f, v)?),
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
    let stream_id = resolve_id(stream_id, &mut pos)?;
    let target =
        target.ok_or_else(|| CliParseError::err("error: missing required --target <host:port>"))?;
    let mut pairs: Vec<(&str, Value)> = vec![
        ("stream_id", Value::String(stream_id)),
        ("target", Value::String(target)),
        ("actor_kind", Value::String(actor)),
        ("actor_id", Value::String(actor_id)),
    ];
    if let Some(c) = count {
        pairs.push(("count", Value::from(c)));
    }
    if let Some(t) = timeout_ms {
        pairs.push(("timeout_ms", Value::from(t)));
    }
    if let Some(ab) = acked_bytes {
        pairs.push(("acked_bytes", Value::from(ab)));
    }
    if let Some(w) = window_ms {
        pairs.push(("window_ms", Value::from(w)));
    }
    if let Some(p) = probed_path {
        pairs.push(("probed_path", Value::String(p)));
    }
    if let Some(lan) = lan_available {
        pairs.push(("lan_available", Value::Bool(lan)));
    }
    if let Some(p2p) = p2p_available {
        pairs.push(("p2p_available", Value::Bool(p2p)));
    }
    Ok(Commands::Stream(Box::new(StreamCommands::Rpc {
        method: "stream.probe",
        params: flx_core::json_obj(&mut pairs),
    })))
}
