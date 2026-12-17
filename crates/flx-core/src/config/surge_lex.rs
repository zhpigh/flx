//! Lexer & protocol-mapping helpers for Shadowrocket / Surge `.conf` profiles.

use crate::config::OutboundProtocol;

pub(super) fn map_surge_protocol(kind: &str) -> Option<OutboundProtocol> {
    match kind {
        "ss" | "shadowsocks" | "custom" => Some(OutboundProtocol::Shadowsocks),
        "ss2022" | "shadowsocks2022" => Some(OutboundProtocol::Shadowsocks2022),
        "vmess" => Some(OutboundProtocol::Vmess),
        "vless" => Some(OutboundProtocol::Vless),
        "anytls" | "any_tls" | "any-tls" => Some(OutboundProtocol::AnyTls),
        "trojan" => Some(OutboundProtocol::Trojan),
        "hysteria2" | "hy2" => Some(OutboundProtocol::Hysteria2),
        "tuic" => Some(OutboundProtocol::Tuic),
        "wireguard" | "wg" => Some(OutboundProtocol::WireGuard),
        "http" | "https" => Some(OutboundProtocol::HttpConnect),
        "socks5" | "socks5-tls" => Some(OutboundProtocol::Socks5),
        "snell" => Some(OutboundProtocol::Snell),
        "ssh" => Some(OutboundProtocol::Ssh),
        "l2tp" | "l2tp-ipsec" | "l2tp_ipsec" => Some(OutboundProtocol::L2tpIpsec),
        "pptp" => Some(OutboundProtocol::Pptp),
        "softether" => Some(OutboundProtocol::SoftEther),
        _ => None,
    }
}

pub(super) fn is_secret_key(key: &str) -> bool {
    matches!(
        key,
        "password" | "username" | "uuid" | "psk" | "private-key" | "private_key" | "token"
    )
}

pub(super) fn strip_surge_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut prev_ch: Option<char> = None;
    let mut slash_start_idx: Option<usize> = None;
    for (idx, ch) in line.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
            slash_start_idx = None;
            prev_ch = Some(ch);
            continue;
        }
        if !in_quotes {
            if ch == '#' || ch == ';' {
                return &line[..idx];
            }
            if ch == '/' {
                if let Some(start) = slash_start_idx {
                    return &line[..start];
                }
                // Only treat `//` as a comment at start-of-line or after whitespace (never `http://`).
                if prev_ch.is_none_or(char::is_whitespace) {
                    slash_start_idx = Some(idx);
                } else {
                    slash_start_idx = None;
                }
            } else {
                slash_start_idx = None;
            }
        }
        prev_ch = Some(ch);
    }
    line
}

pub(super) fn split_csv_respecting_quotes(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => out.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() || !out.is_empty() {
        out.push(cur);
    }
    out
}
