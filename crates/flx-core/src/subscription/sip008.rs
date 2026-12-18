//! Shadowsocks SIP008 JSON subscription parser (`{"version": 1, "servers": [...]}`).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::config::import::set_opt;
use crate::config::legacy::{ImportReport, detect_legacy_warnings};
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};
use crate::subscription::guard::{MAX_SUBSCRIPTION_NODES, has_control_char};
use crate::subscription::normalize::normalize_protocol_node;
use crate::subscription::warnings::{
    ImportWarning, ImportWarningCode, push_import_warning, synthetic_node_name,
};

/// Returns `true` when `root` looks like a SIP008 JSON object (`{"servers": [...]}`).
pub fn is_sip008_json_root(root: &Value) -> bool {
    root.as_object()
        .is_some_and(|m| m.get("servers").and_then(Value::as_array).is_some())
}

/// Parse SIP008 JSON text into an `ImportReport`.
#[inline(never)]
pub fn parse_sip008_json_report(text: &str) -> Result<ImportReport, ConfigError> {
    let root: Value = crate::parse_strict_json_str(text)?;
    let (report, _, _) = parse_sip008_json_value(&root)?;
    Ok(report)
}

/// Parse an already-parsed strict JSON `Value` as SIP008, returning `(report, bytes_used, bytes_remaining)`.
#[inline(never)]
pub fn parse_sip008_json_value(
    root: &Value,
) -> Result<(ImportReport, Option<u64>, Option<u64>), ConfigError> {
    let Some(obj) = root.as_object() else {
        return Err(ConfigError::ParseError(
            "SIP008 JSON root must be an object".to_string(),
        ));
    };
    let Some(servers) = obj.get("servers").and_then(Value::as_array) else {
        return Err(ConfigError::ParseError(
            "SIP008 JSON missing 'servers' array".to_string(),
        ));
    };

    if servers.len() > MAX_SUBSCRIPTION_NODES {
        return Err(ConfigError::ParseError(format!(
            "SIP008 JSON exceeds maximum {MAX_SUBSCRIPTION_NODES} servers"
        )));
    }

    let mut nodes = Vec::with_capacity(servers.len());
    let mut import_warnings = Vec::new();
    let mut skipped_nodes = 0usize;
    for (idx, item) in servers.iter().enumerate() {
        match parse_sip008_server(item, idx) {
            Ok(mut node) => {
                normalize_protocol_node(&mut node);
                nodes.push(node);
            }
            Err(warn) => {
                skipped_nodes += 1;
                push_import_warning(&mut import_warnings, warn);
            }
        }
    }

    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable servers found in SIP008 JSON".to_string(),
        ));
    }

    let bytes_used = obj.get("bytes_used").and_then(Value::as_u64);
    let bytes_remaining = obj.get("bytes_remaining").and_then(Value::as_u64);
    let mut general = BTreeMap::new();
    if let Some(used) = bytes_used {
        set_opt(&mut general, "bytes_used", &used.to_string());
    }
    if let Some(rem) = bytes_remaining {
        set_opt(&mut general, "bytes_remaining", &rem.to_string());
    }
    let legacy_warnings = detect_legacy_warnings(&nodes);
    Ok((
        ImportReport {
            format: "sip008_json".to_string(),
            nodes,
            general,
            legacy_warnings,
            import_warnings,
            skipped_nodes,
            ..Default::default()
        },
        bytes_used,
        bytes_remaining,
    ))
}

fn parse_sip008_server(item: &Value, index: usize) -> Result<OutboundNode, ImportWarning> {
    let Some(entry) = item.as_object() else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::MalformedNode,
            index,
            None,
            "SIP008 server entry is not a JSON object",
        ));
    };
    let raw_name = entry
        .get("remarks")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            entry
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        });
    let Some(server) = entry
        .get("server")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
    else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::EmptyHost,
            index,
            raw_name,
            "SIP008 server missing or empty host",
        ));
    };
    let Some(port) = entry
        .get("server_port")
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .filter(|&p| p > 0)
    else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::InvalidPort,
            index,
            raw_name,
            "SIP008 server has invalid server_port",
        ));
    };
    let Some(method) = entry
        .get("method")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::MalformedNode,
            index,
            raw_name,
            "SIP008 server missing cipher method",
        ));
    };
    let Some(password) = entry
        .get("password")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::MalformedNode,
            index,
            raw_name,
            "SIP008 server missing password",
        ));
    };
    let name = raw_name
        .map(String::from)
        .unwrap_or_else(|| synthetic_node_name("ss", &server, port));
    if has_control_char(&name)
        || has_control_char(&server)
        || has_control_char(method)
        || has_control_char(password)
    {
        return Err(ImportWarning::sanitized(
            ImportWarningCode::ControlCharRejected,
            index,
            None,
            "SIP008 server field contains forbidden control characters",
        ));
    }

    let mut opts = BTreeMap::new();
    set_opt(&mut opts, "cipher", method);
    for key in ["plugin", "plugin_opts"] {
        if let Some(val) = entry
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            if has_control_char(val) {
                return Err(ImportWarning::sanitized(
                    ImportWarningCode::ControlCharRejected,
                    index,
                    None,
                    "SIP008 plugin option contains forbidden control characters",
                ));
            }
            set_opt(&mut opts, key, val.trim());
        }
    }
    strip_reserved_transport_options(&mut opts);

    let protocol = if method.starts_with("2022-") {
        OutboundProtocol::Shadowsocks2022
    } else {
        OutboundProtocol::Shadowsocks
    };
    Ok(OutboundNode::new(
        name,
        protocol,
        server,
        port,
        Some(password.to_string()),
        opts,
    ))
}
