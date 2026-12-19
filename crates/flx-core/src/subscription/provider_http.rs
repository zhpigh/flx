//! Zero-dependency conditional HTTP/1.1 fetcher for Clash `proxy-providers` and `rule-providers`.
//!
//! Supports `ETag` / `If-None-Match` (`304 Not Modified`), strict SSRF IP validation + DNS pinning,
//! bounded header/body reads (anti-OOM), `Content-Length` & `Transfer-Encoding: chunked`, and
//! sanitized errors that NEVER expose raw URLs, query strings, or auth tokens.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, lookup_host};
use tokio::time::timeout;

use crate::subscription::guard::{
    has_control_char, is_globally_routable_node_ip, is_strict_loopback_ip,
    validate_imported_node_host_with_loopback,
};
pub use crate::subscription::provider_types::{
    ProviderFetchError, ProviderHttpFetchConfig, ProviderHttpResponse, sanitize_http_validator,
};

const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;

struct ParsedHttpUrl {
    host: String,
    port: u16,
    host_header: String,
    target: String,
}

fn parse_http_url(raw: &str) -> Result<ParsedHttpUrl, ProviderFetchError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || has_control_char(trimmed) {
        return Err(ProviderFetchError::InvalidUrl(
            "empty, overlong, or control chars",
        ));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(ProviderFetchError::InvalidUrl("missing scheme"));
    };
    if scheme.eq_ignore_ascii_case("https") {
        return Err(ProviderFetchError::UnsupportedScheme(
            "https requires external TLS fetcher",
        ));
    }
    if !scheme.eq_ignore_ascii_case("http") {
        return Err(ProviderFetchError::UnsupportedScheme(
            "only http/https URLs permitted",
        ));
    }
    let (authority, path_raw) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(ProviderFetchError::InvalidUrl(
            "missing host or forbidden userinfo",
        ));
    }
    let (host_raw, port) = parse_authority(authority)?;
    let path_no_frag = path_raw.split('#').next().unwrap_or("/");
    let target = if path_no_frag.is_empty() {
        "/".to_string()
    } else if path_no_frag.starts_with('?') {
        format!("/{path_no_frag}")
    } else {
        path_no_frag.to_string()
    };
    if target.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ProviderFetchError::InvalidUrl("invalid request target"));
    }
    let host_header = match (host_raw.contains(':'), port) {
        (true, 80) => format!("[{host_raw}]"),
        (true, p) => format!("[{host_raw}]:{p}"),
        (false, 80) => host_raw.to_string(),
        (false, p) => format!("{host_raw}:{p}"),
    };
    Ok(ParsedHttpUrl {
        host: host_raw.to_string(),
        port,
        host_header,
        target,
    })
}

fn parse_authority(authority: &str) -> Result<(&str, u16), ProviderFetchError> {
    let (host, port) = if let Some(after) = authority.strip_prefix('[') {
        let (ipv6, tail) = after
            .split_once(']')
            .ok_or(ProviderFetchError::InvalidUrl("unclosed IPv6 bracket"))?;
        let port = if tail.is_empty() {
            80
        } else {
            tail.strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok())
                .filter(|&v| v > 0)
                .ok_or(ProviderFetchError::InvalidUrl("invalid port"))?
        };
        (ipv6, port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let p = p_str
            .parse::<u16>()
            .ok()
            .filter(|&v| v > 0)
            .ok_or(ProviderFetchError::InvalidUrl("invalid port"))?;
        (h, p)
    } else {
        (authority, 80)
    };
    if host.is_empty() {
        return Err(ProviderFetchError::InvalidUrl("empty host"));
    }
    Ok((host, port))
}

/// Fetch a provider URL over HTTP/1.1 with optional `If-None-Match`, strict SSRF pinning,
/// and bounded header/body caps.
pub async fn fetch_provider_http_conditional(
    url: &str,
    if_none_match: Option<&str>,
    cfg: &ProviderHttpFetchConfig,
) -> Result<ProviderHttpResponse, ProviderFetchError> {
    let cfg = cfg.sanitized();
    let parsed = parse_http_url(url)?;
    let canonical =
        validate_imported_node_host_with_loopback(&parsed.host, true, cfg.allow_loopback_for_test)
            .map_err(|_| ProviderFetchError::SsrfBlocked("non-global or forbidden host"))?;
    let addr = resolve_pinned_addr(&canonical, parsed.port, cfg).await?;
    let mut stream = timeout(cfg.timeout, TcpStream::connect(addr))
        .await
        .map_err(|_| ProviderFetchError::Timeout)?
        .map_err(|_| ProviderFetchError::ConnectFailed)?;

    let mut req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: flx-provider/1\r\nAccept: */*\r\n",
        parsed.target, parsed.host_header
    );
    if let Some(etag) = if_none_match.and_then(sanitize_http_validator) {
        req.push_str("If-None-Match: ");
        req.push_str(&etag);
        req.push_str("\r\n");
    }
    req.push_str("Connection: close\r\n\r\n");
    timeout(cfg.timeout, stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| ProviderFetchError::Timeout)?
        .map_err(|_| ProviderFetchError::IoFailed)?;
    read_bounded_http_response(&mut stream, cfg.timeout, cfg.max_body_bytes).await
}

async fn resolve_pinned_addr(
    canonical_host: &str,
    port: u16,
    cfg: ProviderHttpFetchConfig,
) -> Result<SocketAddr, ProviderFetchError> {
    let allowed = |ip: IpAddr| {
        is_globally_routable_node_ip(ip)
            || (cfg.allow_loopback_for_test && is_strict_loopback_ip(ip))
    };
    if let Ok(ip) = canonical_host.parse::<IpAddr>() {
        return allowed(ip)
            .then_some(SocketAddr::new(ip, port))
            .ok_or(ProviderFetchError::SsrfBlocked("non-global IP literal"));
    }
    let addrs = timeout(cfg.timeout, lookup_host((canonical_host, port)))
        .await
        .map_err(|_| ProviderFetchError::Timeout)?
        .map_err(|_| ProviderFetchError::ConnectFailed)?;
    let mut first = None;
    for a in addrs {
        if !allowed(a.ip()) {
            return Err(ProviderFetchError::SsrfBlocked(
                "DNS resolved to non-global IP",
            ));
        }
        first.get_or_insert(a);
    }
    first.ok_or(ProviderFetchError::ConnectFailed)
}

async fn read_bounded_http_response(
    stream: &mut TcpStream,
    io_timeout: Duration,
    max_body_bytes: usize,
) -> Result<ProviderHttpResponse, ProviderFetchError> {
    let mut raw = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];
    let header_end = loop {
        let n = timeout(io_timeout, stream.read(&mut buf))
            .await
            .map_err(|_| ProviderFetchError::Timeout)?
            .map_err(|_| ProviderFetchError::IoFailed)?;
        if n == 0 {
            return Err(ProviderFetchError::MalformedHttpResponse("EOF in headers"));
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if raw.len() > MAX_HTTP_HEADER_BYTES {
            return Err(ProviderFetchError::MalformedHttpResponse(
                "headers exceed 16 KiB",
            ));
        }
    };

    let head = std::str::from_utf8(&raw[..header_end])
        .map_err(|_| ProviderFetchError::MalformedHttpResponse("non-UTF-8 headers"))?;
    let mut lines = head.split("\r\n");
    let mut st = lines
        .next()
        .ok_or(ProviderFetchError::MalformedHttpResponse(
            "missing status line",
        ))?
        .split_whitespace();
    let proto = st.next().unwrap_or("");
    let status_code: u16 = st
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(ProviderFetchError::MalformedHttpResponse("invalid status"))?;
    if !proto.starts_with("HTTP/1.") {
        return Err(ProviderFetchError::MalformedHttpResponse(
            "unsupported HTTP version",
        ));
    }

    let (mut etag, mut last_modified, mut content_length, mut chunked) = (None, None, None, false);
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        if key.eq_ignore_ascii_case("etag") {
            etag = sanitize_http_validator(v);
        } else if key.eq_ignore_ascii_case("last-modified") {
            last_modified = sanitize_http_validator(v);
        } else if key.eq_ignore_ascii_case("content-length") {
            content_length = v.trim().parse::<usize>().ok();
        } else if key.eq_ignore_ascii_case("transfer-encoding")
            && v.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }
    if status_code == 304 {
        return Ok(ProviderHttpResponse {
            status_code,
            etag,
            last_modified,
            body: Vec::new(),
        });
    }
    if content_length.is_some_and(|cl| cl > max_body_bytes) {
        return Err(ProviderFetchError::BodyTooLarge {
            limit_bytes: max_body_bytes,
        });
    }

    let mut body_raw = raw[header_end + 4..].to_vec();
    if body_raw.len() > max_body_bytes {
        return Err(ProviderFetchError::BodyTooLarge {
            limit_bytes: max_body_bytes,
        });
    }
    loop {
        if let Some(cl) = content_length
            && body_raw.len() >= cl
        {
            body_raw.truncate(cl);
            break;
        }
        let n = timeout(io_timeout, stream.read(&mut buf))
            .await
            .map_err(|_| ProviderFetchError::Timeout)?
            .map_err(|_| ProviderFetchError::IoFailed)?;
        if n == 0 {
            break;
        }
        if body_raw.len().saturating_add(n) > max_body_bytes {
            return Err(ProviderFetchError::BodyTooLarge {
                limit_bytes: max_body_bytes,
            });
        }
        body_raw.extend_from_slice(&buf[..n]);
    }
    let body = if chunked {
        decode_chunked_body(&body_raw, max_body_bytes)?
    } else {
        body_raw
    };
    Ok(ProviderHttpResponse {
        status_code,
        etag,
        last_modified,
        body,
    })
}

fn decode_chunked_body(raw: &[u8], limit: usize) -> Result<Vec<u8>, ProviderFetchError> {
    let (mut out, mut pos) = (Vec::new(), 0usize);
    while pos < raw.len() {
        let rel = raw[pos..].windows(2).position(|w| w == b"\r\n").ok_or(
            ProviderFetchError::MalformedHttpResponse("truncated chunk size"),
        )?;
        let line = std::str::from_utf8(&raw[pos..pos + rel])
            .map_err(|_| ProviderFetchError::MalformedHttpResponse("bad chunk UTF-8"))?;
        let len = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| ProviderFetchError::MalformedHttpResponse("bad chunk hex"))?;
        pos += rel + 2;
        if len == 0 {
            return Ok(out);
        }
        if out.len().saturating_add(len) > limit {
            return Err(ProviderFetchError::BodyTooLarge { limit_bytes: limit });
        }
        if pos.saturating_add(len + 2) > raw.len() {
            return Err(ProviderFetchError::MalformedHttpResponse("truncated chunk"));
        }
        out.extend_from_slice(&raw[pos..pos + len]);
        pos += len + 2;
    }
    Err(ProviderFetchError::MalformedHttpResponse(
        "missing zero chunk",
    ))
}
