//! Shadowsocks SIP008 JSON subscription parser (`{"version": 1, "servers": [...]}`).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::config::import::set_opt;
use crate::config::legacy::{ImportReport, detect_legacy_warnings};
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};
use crate::subscription::guard::{MAX_SUBSCRIPTION_NODES, has_control_char};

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

    let mut nodes = Vec::with_capacity(servers.len().min(MAX_SUBSCRIPTION_NODES));
    for item in servers {
        let Some(entry) = item.as_object() else {
            return Err(ConfigError::ParseError(
                "SIP008 server entry must be a JSON object".to_string(),
            ));
        };
        if nodes.len() >= MAX_SUBSCRIPTION_NODES {
            return Err(ConfigError::ParseError(format!(
                "SIP008 JSON exceeds maximum {MAX_SUBSCRIPTION_NODES} servers"
            )));
        }
        let server = entry
            .get("server")
            .and_then(Value::as_str)
            .ok_or_else(|| ConfigError::ParseError("SIP008 server missing 'server'".to_string()))?
            .to_string();
        let port = entry
            .get("server_port")
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
            .ok_or_else(|| {
                ConfigError::ParseError(format!("SIP008 invalid server_port for '{server}'"))
            })?;
        let method = entry
            .get("method")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ConfigError::ParseError(format!("SIP008 missing method for '{server}'"))
            })?;
        if has_control_char(method) {
            return Err(ConfigError::ParseError(
                "SIP008 method contains forbidden control characters".to_string(),
            ));
        }
        let password = entry
            .get("password")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ConfigError::ParseError(format!("SIP008 missing password for '{server}'"))
            })?;
        if has_control_char(password) {
            return Err(ConfigError::ParseError(
                "SIP008 password contains forbidden control characters".to_string(),
            ));
        }

        let name = entry
            .get("remarks")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                entry
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .map(String::from)
            .unwrap_or_else(|| format!("ss-{server}:{port}"));
        if has_control_char(&name) {
            return Err(ConfigError::ParseError(
                "SIP008 remarks/id contains forbidden control characters".to_string(),
            ));
        }

        let mut opts = BTreeMap::new();
        set_opt(&mut opts, "cipher", method);
        if let Some(plugin) = entry
            .get("plugin")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            if has_control_char(plugin) {
                return Err(ConfigError::ParseError(
                    "SIP008 plugin contains forbidden control characters".to_string(),
                ));
            }
            set_opt(&mut opts, "plugin", plugin.trim());
        }
        if let Some(plugin_opts) = entry
            .get("plugin_opts")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            if has_control_char(plugin_opts) {
                return Err(ConfigError::ParseError(
                    "SIP008 plugin_opts contains forbidden control characters".to_string(),
                ));
            }
            set_opt(&mut opts, "plugin_opts", plugin_opts.trim());
        }
        strip_reserved_transport_options(&mut opts);

        let protocol = if method.starts_with("2022-") {
            OutboundProtocol::Shadowsocks2022
        } else {
            OutboundProtocol::Shadowsocks
        };
        nodes.push(OutboundNode::new(
            name,
            protocol,
            server,
            port,
            Some(password.to_string()),
            opts,
        ));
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
            ..Default::default()
        },
        bytes_used,
        bytes_remaining,
    ))
}
