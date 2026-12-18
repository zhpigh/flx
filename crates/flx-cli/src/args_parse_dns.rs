//! Compact CLI parser for `flxctl dns stats|flush|explain`
//! (Wave 73 anti-poisoning split-DNS cache & MagicDNS diagnostic control plane).

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{Cursor, no_extra_pos, split_flag, unexpected_flag};

#[inline(never)]
pub(crate) fn parse_dns_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'dns' (stats|flush|explain)",
        ));
    };
    match sub.as_str() {
        "stats" => parse_stats(rest),
        "flush" => parse_flush(rest),
        "explain" => parse_explain(rest),
        other => Err(unexpected_flag(other)),
    }
}

fn parse_stats(rest: &[String]) -> Result<Commands, CliParseError> {
    if let Some(tok) = rest.first() {
        return Err(unexpected_flag(tok));
    }
    Ok(Commands::Dns {
        method: "dns.cache_stats",
        params: flx_core::json_empty_obj(),
    })
}

fn parse_flush(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut domain, mut circle_id) = (None, None);
    let (mut actor, mut actor_id) = ("human".to_string(), "cli".to_string());

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--domain" => domain = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--actor" => actor = cur.take_val(f, v)?,
            "--actor-id" => actor_id = cur.take_val(f, v)?,
            _ => return Err(unexpected_flag(tok)),
        }
    }
    if domain.is_none() && !pos.is_empty() {
        domain = Some(pos.remove(0));
    }
    no_extra_pos(&pos)?;
    let mut pairs: Vec<(&str, Value)> = vec![
        ("actor_kind", Value::String(actor)),
        ("actor_id", Value::String(actor_id)),
    ];
    if let Some(dom) = domain {
        pairs.push(("domain", Value::String(dom)));
    }
    if let Some(cid) = circle_id {
        pairs.push(("circle_id", Value::String(cid)));
    }
    Ok(Commands::Dns {
        method: "dns.flush_cache",
        params: flx_core::json_obj(&mut pairs),
    })
}

fn parse_explain(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut cur = Cursor::new(rest);
    let mut pos: Vec<String> = Vec::new();
    let (mut domain, mut circle_id) = (None, None);
    let mut answer_ips: Vec<Value> = Vec::new();

    while let Some(tok) = cur.next_token() {
        if !tok.starts_with("--") {
            pos.push(tok.to_string());
            continue;
        }
        let (f, v) = split_flag(tok);
        match f {
            "--domain" => domain = Some(cur.take_val(f, v)?),
            "--circle" | "--circle-id" => circle_id = Some(cur.take_val(f, v)?),
            "--answer-ip" => answer_ips.push(Value::String(cur.take_val(f, v)?)),
            _ => return Err(unexpected_flag(tok)),
        }
    }
    let domain = domain
        .or_else(|| (!pos.is_empty()).then(|| pos.remove(0)))
        .ok_or_else(|| CliParseError::err("error: missing required --domain <domain>"))?;
    no_extra_pos(&pos)?;
    let mut pairs: Vec<(&str, Value)> = vec![("domain", Value::String(domain))];
    if let Some(cid) = circle_id {
        pairs.push(("circle_id", Value::String(cid)));
    }
    if !answer_ips.is_empty() {
        pairs.push(("answer_ips", Value::Array(answer_ips)));
    }
    Ok(Commands::Dns {
        method: "dns.explain_split",
        params: flx_core::json_obj(&mut pairs),
    })
}
