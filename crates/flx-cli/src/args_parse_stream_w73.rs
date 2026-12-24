//! Compact CLI parsers for Wave 73 `flxctl stream fec-encode|fec-recover|probe`.

use flx_core::cjson as json;
use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_rpc_table};

const FEC_ENCODE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--frame-b64", "frames_b64", FlagKind::StrList),
    FlagSpec::new("--block-id", "block_id", FlagKind::U64),
    FlagSpec::new("--parity-shards", "parity_shards", FlagKind::U8),
    FlagSpec::new("--redundancy-bps", "redundancy_bps", FlagKind::U16),
    FlagSpec::new("--sender-peer", "sender_peer_id", FlagKind::Str),
    FlagSpec::new("--sender-peer-id", "sender_peer_id", FlagKind::Str),
    FlagSpec::new("--max-age-ms", "max_age_ms", FlagKind::U64),
    FlagSpec::new("--expires-at-ms", "expires_at_ms", FlagKind::U64),
];

const PROBE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--target", "target", FlagKind::Str),
    FlagSpec::new("--count", "count", FlagKind::U64),
    FlagSpec::new("--timeout-ms", "timeout_ms", FlagKind::U64),
    FlagSpec::new("--acked-bytes", "acked_bytes", FlagKind::U64),
    FlagSpec::new("--window-ms", "window_ms", FlagKind::U32),
    FlagSpec::new("--probed-path", "probed_path", FlagKind::Str),
    FlagSpec::new("--path", "probed_path", FlagKind::Str),
    FlagSpec::new("--lan-available", "lan_available", FlagKind::Bool),
    FlagSpec::new("--p2p-available", "p2p_available", FlagKind::Bool),
];

pub(crate) fn parse_fec_encode(rest: &[String]) -> Result<Commands, CliParseError> {
    parse_rpc_table(
        "stream.fec_encode",
        rest,
        FEC_ENCODE_SPECS,
        TableOpts {
            pos_key: Some("stream_id"),
            req_pos: true,
            req_keys: &["frames_b64"],
            default_actor: true,
        },
    )
}

pub(crate) fn parse_probe(rest: &[String]) -> Result<Commands, CliParseError> {
    parse_rpc_table(
        "stream.probe",
        rest,
        PROBE_SPECS,
        TableOpts {
            pos_key: Some("stream_id"),
            req_pos: true,
            req_keys: &["target"],
            default_actor: true,
        },
    )
}

pub(crate) fn parse_fec_recover(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let mut shards: Vec<Value> = Vec::new();
    let mut pairs: Vec<(&str, Value)> = Vec::new();
    let (mut has_id, mut has_block, mut has_data, mut has_parity) = (false, false, false, false);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--id" | "--stream-id" => {
                has_id = true;
                pairs.push(("stream_id", Value::String(cur.take_val(f, v)?)));
            }
            "--block-id" => {
                has_block = true;
                pairs.push(("block_id", Value::from(cur.take_num::<u64>(f, v)?)));
            }
            "--data-shards" => {
                has_data = true;
                pairs.push(("data_shards", Value::from(cur.take_num::<u8>(f, v)?)));
            }
            "--parity-shards" => {
                has_parity = true;
                pairs.push(("parity_shards", Value::from(cur.take_num::<u8>(f, v)?)));
            }
            "--shard" => {
                let raw = cur.take_val(f, v)?;
                let mut parts = raw.splitn(3, ':');
                let idx: u64 =
                    parts.next().unwrap_or("").parse().map_err(|_| {
                        CliParseError::err("error: --shard must be <idx>:<b64>:<mac>")
                    })?;
                let (b64, mac) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                if b64.is_empty() || mac.is_empty() {
                    return Err(CliParseError::err(
                        "error: --shard must be <idx>:<b64>:<mac>",
                    ));
                }
                shards.push(json!({ "shard_index": idx, "payload_b64": b64, "circle_mac": mac }));
            }
            "--sender-peer" | "--sender-peer-id" => {
                pairs.push(("sender_peer_id", Value::String(cur.take_val(f, v)?)));
            }
            "--direction" => pairs.push(("direction", Value::String(cur.take_val(f, v)?))),
            "--expires-at-ms" => {
                pairs.push(("expires_at_ms", Value::from(cur.take_num::<u64>(f, v)?)));
            }
            "--max-age-ms" => pairs.push(("max_age_ms", Value::from(cur.take_num::<u64>(f, v)?))),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if !has_id {
        if !pos.is_empty() {
            pairs.push(("stream_id", Value::String(pos.remove(0))));
        } else {
            return Err(CliParseError::err(
                "error: missing required --id <stream_id>",
            ));
        }
    }
    no_extra_pos(&pos)?;
    if !has_block || !has_data || !has_parity || shards.is_empty() {
        return Err(CliParseError::err(
            "error: missing required --block-id, --data-shards, --parity-shards, or --shard",
        ));
    }
    pairs.push(("shards", Value::Array(shards)));
    pairs.push(("actor_kind", Value::String(actor)));
    pairs.push(("actor_id", Value::String(actor_id)));
    Ok(Commands::Rpc {
        method: "stream.fec_recover",
        params: flx_core::json_obj(&mut pairs),
    })
}
