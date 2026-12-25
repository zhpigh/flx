//! Standards-compliant HAR 1.2 exporter with mandatory defense-in-depth redaction.

use crate::cjson as json;
use serde_json::Value;

use crate::capture::privacy::{
    CAPTURE_REDACTED, is_sensitive_query_key, looks_like_secret_value, redact_header_value,
    redact_url,
};
use crate::capture::types::{HeaderPair, WaterfallEntry};

/// Export captured waterfall entries as a standards-compliant, strictly redacted HAR 1.2 JSON string.
///
/// Every URL, query parameter, cookie, request header, and response header is re-redacted
/// at export time so `Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie`,
/// `X-Api-Key`, `Token`, and sensitive query parameters are guaranteed to appear as `[REDACTED]`.
pub fn export_har_1_2(entries: &[WaterfallEntry]) -> String {
    let har_entries: Vec<Value> = entries.iter().map(waterfall_entry_to_har).collect();
    let creator = json!({
        "name": "flx",
        "version": env!("CARGO_PKG_VERSION"),
    });
    let log = json!({
        "version": "1.2",
        "creator": creator,
        "entries": har_entries,
    });
    let root = json!({ "log": log });
    crate::to_compact_json_string(&root).unwrap_or_else(|_| {
        r#"{"log":{"version":"1.2","creator":{"name":"flx","version":"1.0.0"},"entries":[]}}"#
            .to_string()
    })
}

fn waterfall_entry_to_har(e: &WaterfallEntry) -> Value {
    let safe_url = redact_url(&e.url);
    let query_string = extract_redacted_query_pairs(&safe_url);
    let req_headers = har_headers(&e.request_headers);
    let resp_headers = har_headers(&e.response_headers);
    let status = e.status.unwrap_or(0);
    let status_text = http_reason_phrase(status);
    let mime = e
        .response_content_type
        .as_deref()
        .unwrap_or("application/octet-stream");

    let dns = e.dns_ms.map(|v| v as i64).unwrap_or(-1);
    let connect = e.connect_ms.map(|v| v as i64).unwrap_or(-1);
    let ssl = e.tls_ms.map(|v| v as i64).unwrap_or(-1);
    let wait = e.ttfb_ms.map(|v| v as i64).unwrap_or(-1);
    let total = e.total_ms.map(|v| v as i64).unwrap_or(-1);
    let receive = match (e.total_ms, e.ttfb_ms) {
        (Some(tot), Some(ttfb)) => tot.saturating_sub(ttfb) as i64,
        _ => -1,
    };

    let empty_arr = Value::Array(Vec::new());
    let req = json!({
        "method": &e.method,
        "url": safe_url,
        "httpVersion": "HTTP/1.1",
        "cookies": &empty_arr,
        "headers": req_headers,
        "queryString": query_string,
        "headersSize": -1i64,
        "bodySize": e.request_bytes,
    });
    let content = json!({
        "size": e.response_bytes,
        "mimeType": mime,
    });
    let resp = json!({
        "status": status,
        "statusText": status_text,
        "httpVersion": "HTTP/1.1",
        "cookies": &empty_arr,
        "headers": resp_headers,
        "content": content,
        "redirectURL": "",
        "headersSize": -1i64,
        "bodySize": e.response_bytes,
    });
    let timings = json!({
        "dns": dns,
        "connect": connect,
        "ssl": ssl,
        "send": -1i64,
        "wait": wait,
        "receive": receive,
    });
    let flx_meta = json!({
        "id": &e.id,
        "host": &e.host,
        "decrypted": e.decrypted,
        "bypassed_reason": e.bypassed_reason.map(|r| r.as_str()),
        "rewritten": e.rewritten,
        "mocked": e.mocked,
        "matched_rule_id": &e.matched_rule_id,
    });
    json!({
        "startedDateTime": format_unix_ms_iso8601(e.started_at_ms),
        "time": total,
        "request": req,
        "response": resp,
        "cache": json!({}),
        "timings": timings,
        "_flx": flx_meta,
    })
}

fn har_headers(headers: &[HeaderPair]) -> Vec<Value> {
    headers
        .iter()
        .map(|h| {
            json!({
                "name": h.name,
                "value": redact_header_value(&h.name, &h.value),
            })
        })
        .collect()
}

fn extract_redacted_query_pairs(safe_url: &str) -> Vec<Value> {
    let without_frag = safe_url.split('#').next().unwrap_or(safe_url);
    let Some((_, query)) = without_frag.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (name, val) = pair.split_once('=').unwrap_or((pair, ""));
            let safe_val = if is_sensitive_query_key(name) || looks_like_secret_value(val) {
                CAPTURE_REDACTED
            } else {
                val
            };
            json!({ "name": name, "value": safe_val })
        })
        .collect()
}

fn http_reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

/// Format Unix epoch milliseconds as UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SS.mmmZ`) with zero deps.
pub fn format_unix_ms_iso8601(unix_ms: u64) -> String {
    let total_secs = unix_ms / 1000;
    let millis = unix_ms % 1000;
    let days = (total_secs / 86_400) as i64;
    let rem = total_secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}

/// Howard Hinnant's civil-from-days algorithm (days since 1970-01-01 -> `(Y, M, D)`).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}
