//! URI/proxy-scheme redaction, JSON string unescaping, and bounded percent-decoding helpers.

use crate::feedback::schema::RedactionReport;

pub(crate) const PROXY_SCHEME_NAMES: &[&str] = &[
    "clash-verge",
    "shadowrocket",
    "hysteria2",
    "wireguard",
    "hysteria",
    "clash",
    "vmess",
    "vless",
    "trojan",
    "socks5",
    "socks",
    "surge",
    "tuic",
    "hy2",
    "ssr",
    "sub",
    "wss",
    "ftp",
    "ss",
    "wg",
    "ws",
];

const ALL_URI_SCHEME_NAMES: &[&str] = &[
    "https",
    "http",
    "clash-verge",
    "shadowrocket",
    "hysteria2",
    "wireguard",
    "hysteria",
    "clash",
    "vmess",
    "vless",
    "trojan",
    "socks5",
    "socks",
    "surge",
    "tuic",
    "hy2",
    "ssr",
    "sub",
    "wss",
    "ftp",
    "ss",
    "wg",
    "ws",
];

pub(crate) fn redact_urls_and_proxy_uris(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let slice = &input[i..];
        let prev_is_ident = i > 0
            && input[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if !prev_is_ident && let Some((scheme_name, sep_end)) = match_uri_scheme(slice) {
            let end = scan_uri_end(slice, sep_end);
            let decoded_chunk = percent_decode_bounded(&slice[..end], 2).to_ascii_lowercase();
            let tag = if PROXY_SCHEME_NAMES.contains(&scheme_name) {
                "[REDACTED_PROXY_URI]"
            } else if decoded_chunk.contains("token=")
                || decoded_chunk.contains("secret=")
                || decoded_chunk.contains("subscribe")
                || decoded_chunk.contains("/sub")
                || decoded_chunk.contains('@')
            {
                "[REDACTED_SUB_URL]"
            } else {
                "[REDACTED_URL]"
            };
            out.push_str(tag);
            report.urls_and_subs_stripped += 1;
            i += end;
        } else if let Some(ch) = slice.chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn match_uri_scheme(slice: &str) -> Option<(&'static str, usize)> {
    let bytes = slice.as_bytes();
    for &scheme in ALL_URI_SCHEME_NAMES {
        let slen = scheme.len();
        if bytes.len() <= slen || !bytes[..slen].eq_ignore_ascii_case(scheme.as_bytes()) {
            continue;
        }
        let mut pos = slen;
        pos += match_encoded_token(&bytes[pos..], b":", b"%3a", b"%253a")?;
        pos += match_encoded_token(&bytes[pos..], b"/", b"%2f", b"%252f")?;
        pos += match_encoded_token(&bytes[pos..], b"/", b"%2f", b"%252f")?;
        return Some((scheme, pos));
    }
    None
}

fn match_encoded_token(bytes: &[u8], plain: &[u8], enc1: &[u8], enc2: &[u8]) -> Option<usize> {
    for pat in [plain, enc1, enc2] {
        if bytes.len() >= pat.len() && bytes[..pat.len()].eq_ignore_ascii_case(pat) {
            return Some(pat.len());
        }
    }
    None
}

fn scan_uri_end(slice: &str, start: usize) -> usize {
    let mut end = start;
    let tail = &slice[start..];
    for (off, ch) in tail.char_indices() {
        if ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>' | ')' | ']' | '}' | ';') {
            break;
        }
        if ch == ',' {
            let next = tail[off + 1..].chars().next();
            if next.is_none_or(|c| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '}')) {
                break;
            }
        }
        end = start + off + ch.len_utf8();
    }
    end
}

pub(crate) fn unescape_json_strings(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(&next) = chars.peek()
        {
            match next {
                '\\' | '/' | '"' => {
                    out.push(next);
                    chars.next();
                    continue;
                }
                't' => {
                    out.push('\t');
                    chars.next();
                    continue;
                }
                'n' => {
                    out.push('\n');
                    chars.next();
                    continue;
                }
                'r' => {
                    out.push('\r');
                    chars.next();
                    continue;
                }
                'u' => {
                    let mut clone = chars.clone();
                    clone.next();
                    let hex: String = clone.by_ref().take(4).collect();
                    if hex.len() == 4
                        && let Ok(code) = u32::from_str_radix(&hex, 16)
                        && let Some(decoded) = char::from_u32(code)
                    {
                        out.push(decoded);
                        chars = clone;
                        continue;
                    }
                }
                _ => {}
            }
        }
        out.push(ch);
    }
    out
}

pub(crate) fn percent_decode_bounded(input: &str, rounds: usize) -> String {
    let mut current = input.to_string();
    for _ in 0..rounds {
        let next = percent_decode_once(&current);
        if next == current {
            break;
        }
        current = next;
    }
    current
}

fn percent_decode_once(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            let val = (hi << 4) | lo;
            if val.is_ascii() && (val >= 0x20 || val == b'\t' || val == b'\n') {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
