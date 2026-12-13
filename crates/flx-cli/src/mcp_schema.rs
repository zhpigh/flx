use serde_json::{Value, json};

/// Static JSON Schema definitions for the 9 native MCP tools exposed by `flxctl mcp`.
pub fn mcp_tool_definitions() -> Value {
    json!([
        {
            "name": "flx_status",
            "description": "Read current flx control-plane status, routing mode, theme/locale preferences, monotonic state_version, pending 2PC transaction, and active lease counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "locale": { "type": "string", "description": "Optional BCP-47 locale override" }
                }
            }
        },
        {
            "name": "flx_list_nodes",
            "description": "List all built-in and imported outbound nodes.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "flx_probe_target",
            "description": "Run a real TCP connectivity probe against a host and port.",
            "inputSchema": {
                "type": "object",
                "required": ["host", "port"],
                "properties": {
                    "host": { "type": "string" },
                    "port": { "type": "integer", "minimum": 1, "maximum": 65535 },
                    "timeout_ms": { "type": "integer", "default": 2000 }
                }
            }
        },
        {
            "name": "flx_diagnose",
            "description": "Run end-to-end single-URL diagnosis (Fake-IP/DNS -> rule match -> outbound -> TCP probe -> localized root-cause advice).",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": { "type": "string" },
                    "timeout_ms": { "type": "integer", "default": 2000 },
                    "locale": { "type": "string" }
                }
            }
        },
        {
            "name": "flx_switch_mode",
            "description": "Propose switching routing mode (rule|global|direct) as an AI actor (2PC dead-man's switch), or confirm a pending tx via confirm_tx_id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["rule", "global", "direct"] },
                    "confirm_tx_id": { "type": "string" },
                    "reason": { "type": "string" }
                }
            }
        },
        {
            "name": "flx_select_node",
            "description": "Propose selecting the primary outbound node (2PC-protected for AI actors).",
            "inputSchema": {
                "type": "object",
                "required": ["outbound"],
                "properties": {
                    "outbound": { "type": "string" },
                    "reason": { "type": "string" }
                }
            }
        },
        {
            "name": "flx_add_temp_rule",
            "description": "Add a TTL-scoped ephemeral overlay rule (enforces Anti-Self-Lockout pins and never mutates permanent profile).",
            "inputSchema": {
                "type": "object",
                "required": ["match_type", "value", "outbound"],
                "properties": {
                    "match_type": { "type": "string", "enum": ["domain_exact", "domain_suffix", "domain_keyword", "ip_cidr"] },
                    "value": { "type": "string" },
                    "outbound": { "type": "string" },
                    "ttl_secs": { "type": "integer", "default": 60 },
                    "reason": { "type": "string" },
                    "client_plane": { "type": "string", "enum": ["ori", "emo", "flx", "mgo", "sen", "user"] },
                    "qos_class": { "type": "string", "enum": ["signaling", "realtime_av", "spatial_sensor", "control_tunnel", "database_long_lived", "object_stream", "bulk"] },
                    "trust": { "type": "string", "enum": ["trusted_user", "untrusted_external"] }
                }
            }
        },
        {
            "name": "flx_create_isolated_proxy",
            "description": "Spawn a TTL-scoped isolated local proxy port (127.0.0.1:0, HTTP CONNECT + SOCKS5) bound to a specific outbound without mutating global routes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "outbound": { "type": "string", "default": "direct" },
                    "ttl_secs": { "type": "integer", "default": 120 },
                    "reason": { "type": "string" },
                    "client_plane": { "type": "string", "enum": ["ori", "emo", "flx", "mgo", "sen", "user"] },
                    "qos_class": { "type": "string", "enum": ["signaling", "realtime_av", "spatial_sensor", "control_tunnel", "database_long_lived", "object_stream", "bulk"] },
                    "trust": { "type": "string", "enum": ["trusted_user", "untrusted_external"] }
                }
            }
        },
        {
            "name": "flx_rollback",
            "description": "Immediately roll back routing state to the latest or specified immutable snapshot.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "snapshot_id": { "type": "string" },
                    "reason": { "type": "string" }
                }
            }
        }
    ])
}
