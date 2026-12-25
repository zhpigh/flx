//! Shared table-driven CLI flag parser producing compact JSON RPC payloads without
//! duplicating flag-matching loops across subcommand parsers.

use serde_json::{Map, Value};

use crate::args::{BlobRpcCmd, BlobSource, CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

#[derive(Clone, Copy)]
enum FlagKind {
    Str,
    U64,
    U32,
    U16,
    U8,
    Bool,
    BoolOptTrue,
    ConstBool(bool),
    StrList,
    CsvList,
}

fn lookup_flag_spec(specs: &str, flag: &str) -> Option<(String, FlagKind)> {
    for entry in specs.split(',') {
        if entry.is_empty() {
            continue;
        }
        let (lhs, kind_ch) = entry.rsplit_once(':')?;
        let (f, key_opt) = match lhs.split_once('=') {
            Some((f, k)) => (f, Some(k)),
            None => (lhs, None),
        };
        if f == flag {
            let kind = match kind_ch {
                "s" => FlagKind::Str,
                "u" => FlagKind::U64,
                "3" => FlagKind::U32,
                "2" => FlagKind::U16,
                "1" => FlagKind::U8,
                "b" => FlagKind::Bool,
                "B" => FlagKind::BoolOptTrue,
                "T" => FlagKind::ConstBool(true),
                "F" => FlagKind::ConstBool(false),
                "L" => FlagKind::StrList,
                "C" => FlagKind::CsvList,
                _ => return None,
            };
            let key = match key_opt {
                Some(k) => k.to_string(),
                None => f.trim_start_matches('-').replace('-', "_"),
            };
            return Some((key, kind));
        }
    }
    None
}

#[derive(Clone, Copy)]
pub(crate) enum DefaultVal {
    Str(&'static str),
    U64(u64),
}

#[derive(Clone, Copy)]
pub(crate) struct TableOpts {
    pub(crate) pos_key: Option<&'static str>,
    pub(crate) req_pos: bool,
    pub(crate) req_keys: &'static [&'static str],
    pub(crate) default_actor: bool,
}

impl TableOpts {
    pub(crate) const EMPTY: Self = Self {
        pos_key: None,
        req_pos: false,
        req_keys: &[],
        default_actor: false,
    };
}

/// Parse `args` according to a compact comma-separated `specs` string into a JSON object `Value`.
#[inline(never)]
pub(crate) fn parse_table_value(
    args: &[String],
    specs: &str,
    opts: TableOpts,
) -> Result<Value, CliParseError> {
    let mut cur = Cursor::new(args);
    let mut pos: Vec<String> = Vec::new();
    let mut map: Map<String, Value> = Map::new();
    let allow_pos = opts.pos_key.is_some();

    while let Some(tok) = cur.next_token() {
        if allow_pos && tok == "--" && !cur.positional_only {
            cur.positional_only = true;
            continue;
        }
        let is_declared_short = tok.starts_with('-')
            && !tok.starts_with("--")
            && lookup_flag_spec(specs, split_flag(tok).0).is_some();
        if allow_pos && (cur.positional_only || (!tok.starts_with("--") && !is_declared_short)) {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        if opts.default_actor && (f == "--actor" || f == "--actor-id") {
            let key = if f == "--actor" {
                "actor_kind"
            } else {
                "actor_id"
            };
            map.insert(key.to_string(), Value::String(cur.take_val(f, v)?));
            continue;
        }
        let Some((key, kind)) = lookup_flag_spec(specs, f) else {
            return Err(unexpected_flag(tok));
        };
        match kind {
            FlagKind::Str => {
                map.insert(key, Value::String(cur.take_val(f, v)?));
            }
            FlagKind::U64 => {
                map.insert(key, Value::from(cur.take_num::<u64>(f, v)?));
            }
            FlagKind::U32 => {
                map.insert(key, Value::from(cur.take_num::<u32>(f, v)?));
            }
            FlagKind::U16 => {
                map.insert(key, Value::from(cur.take_num::<u16>(f, v)?));
            }
            FlagKind::U8 => {
                map.insert(key, Value::from(cur.take_num::<u8>(f, v)?));
            }
            FlagKind::Bool => {
                map.insert(key, Value::Bool(cur.take_bool(f, v)?));
            }
            FlagKind::BoolOptTrue => {
                let b = match v {
                    Some(_) => cur.take_bool(f, v)?,
                    None => true,
                };
                map.insert(key, Value::Bool(b));
            }
            FlagKind::ConstBool(b) => {
                if v.is_some() {
                    return Err(unexpected_flag(tok));
                }
                map.insert(key, Value::Bool(b));
            }
            FlagKind::StrList => {
                let item = Value::String(cur.take_val(f, v)?);
                push_array_item(&mut map, &key, item);
            }
            FlagKind::CsvList => {
                let raw = cur.take_val(f, v)?;
                for part in raw.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        push_array_item(&mut map, &key, Value::String(trimmed.to_string()));
                    }
                }
            }
        }
    }

    if let Some(pk) = opts.pos_key {
        if !map.contains_key(pk) {
            if !pos.is_empty() {
                map.insert(pk.to_string(), Value::String(pos.remove(0)));
            } else if opts.req_pos {
                return Err(CliParseError::err(format!(
                    "error: missing required <{pk}>"
                )));
            }
        }
        no_extra_pos(&pos)?;
    }
    for &rk in opts.req_keys {
        if !map.contains_key(rk) {
            return Err(CliParseError::err(format!("error: missing required {rk}")));
        }
    }
    if opts.default_actor {
        map.entry("actor_kind".to_string())
            .or_insert_with(|| Value::String("human".to_string()));
        map.entry("actor_id".to_string())
            .or_insert_with(|| Value::String("cli".to_string()));
    }
    Ok(Value::Object(map))
}

#[inline(never)]
pub(crate) fn parse_rpc_table(
    method: &'static str,
    args: &[String],
    specs: &str,
    opts: TableOpts,
) -> Result<Commands, CliParseError> {
    Ok(Commands::Rpc {
        method,
        params: parse_table_value(args, specs, opts)?,
    })
}

#[inline(never)]
pub(crate) fn parse_rpc_table_defaults(
    method: &'static str,
    args: &[String],
    specs: &str,
    opts: TableOpts,
    defaults: &[(&'static str, DefaultVal)],
) -> Result<Commands, CliParseError> {
    let mut val = parse_table_value(args, specs, opts)?;
    if let Value::Object(ref mut map) = val {
        for &(k, dv) in defaults {
            map.entry(k.to_string()).or_insert_with(|| match dv {
                DefaultVal::Str(s) => Value::String(s.to_string()),
                DefaultVal::U64(n) => Value::from(n),
            });
        }
    }
    Ok(Commands::Rpc {
        method,
        params: val,
    })
}

#[inline(never)]
pub(crate) fn parse_empty_rpc(
    method: &'static str,
    args: &[String],
) -> Result<Commands, CliParseError> {
    if let Some(tok) = args.first() {
        return Err(unexpected_flag(tok));
    }
    Ok(Commands::Rpc {
        method,
        params: flx_core::json_empty_obj(),
    })
}

#[inline(never)]
pub(crate) fn parse_blob_rpc(
    method: &'static str,
    field: &'static str,
    args: &[String],
    specs: &str,
    opts: TableOpts,
    limits: (usize, usize, bool),
) -> Result<Commands, CliParseError> {
    let mut val = parse_table_value(args, specs, opts)?;
    let map = val.as_object_mut().expect("table returns object");
    let file_src = map
        .remove("__blob_file")
        .and_then(|v| v.as_str().map(str::to_string));
    let use_stdin = map
        .remove("__blob_stdin")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let inline_b64 = map
        .remove("__blob_inline")
        .and_then(|v| v.as_str().map(str::to_string));
    let raw_bytes = map
        .remove("__blob_raw")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let src_count = usize::from(file_src.is_some())
        + usize::from(use_stdin)
        + usize::from(inline_b64.is_some());
    if src_count > 1 {
        return Err(CliParseError::err(
            "error: specify at most one blob input source (file, --stdin, or inline base64)",
        ));
    }
    let source = if let Some(path) = file_src {
        BlobSource::File(path)
    } else if let Some(b64) = inline_b64 {
        if raw_bytes {
            return Err(CliParseError::err(
                "error: --raw cannot be combined with inline base64 input",
            ));
        }
        BlobSource::Inline(b64)
    } else {
        BlobSource::Stdin
    };
    Ok(Commands::BlobRpc(Box::new(BlobRpcCmd {
        method,
        field,
        params: val,
        source,
        raw_bytes,
        max_raw_bytes: limits.0,
        max_b64_bytes: limits.1,
        fill_chunk_sha256: limits.2,
    })))
}

#[inline(never)]
fn push_array_item(map: &mut Map<String, Value>, key: &str, item: Value) {
    match map.get_mut(key) {
        Some(Value::Array(arr)) => arr.push(item),
        _ => {
            map.insert(key.to_string(), Value::Array(vec![item]));
        }
    }
}
