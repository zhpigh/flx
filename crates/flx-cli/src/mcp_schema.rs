use serde_json::Value;

const PLANE_QOS_TRUST_JSON: &str = r#"{"client_plane":{"type":"string","enum":["ori","emo","flx","mgo","sen","user"]},"qos_class":{"type":"string","enum":["signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_stream","bulk"]},"trust":{"type":"string","enum":["trusted_user","untrusted_external"]}}"#;

const PLANE_TAGGED_TOOLS: &[&str] = &[
    "flx_add_temp_rule",
    "flx_create_isolated_proxy",
    "flx_heal",
    "flx_mesh_expose",
    "flx_intent_connect",
];

const MCP_TOOLS_JSON: &str = concat!(
    r#"[{"name":"flx_status","description":"Read current flx control-plane status, routing mode, theme/locale preferences, monotonic state_version, pending 2PC transaction, and active lease counts.","inputSchema":{"type":"object","properties":{"locale":{"type":"string","description":"Optional BCP-47 locale override"}}}},"#,
    r#"{"name":"flx_list_nodes","description":"List all built-in and imported outbound nodes.","inputSchema":{"type":"object","properties":{}}},"#,
    r#"{"name":"flx_probe_target","description":"Run a real TCP connectivity probe against a host and port.","inputSchema":{"type":"object","required":["host","port"],"properties":{"host":{"type":"string"},"port":{"type":"integer","minimum":1,"maximum":65535},"timeout_ms":{"type":"integer","default":2000}}}},"#,
    r#"{"name":"flx_diagnose","description":"Run end-to-end single-URL diagnosis (Fake-IP/DNS -> rule match -> outbound -> TCP probe -> localized root-cause advice).","inputSchema":{"type":"object","required":["url"],"properties":{"url":{"type":"string"},"timeout_ms":{"type":"integer","default":2000},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_switch_mode","description":"Propose switching routing mode (rule|global|direct) as an AI actor (2PC dead-man's switch), or confirm a pending tx via confirm_tx_id.","inputSchema":{"type":"object","properties":{"mode":{"type":"string","enum":["rule","global","direct"]},"confirm_tx_id":{"type":"string"},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_select_node","description":"Propose selecting the primary outbound node (2PC-protected for AI actors).","inputSchema":{"type":"object","required":["outbound"],"properties":{"outbound":{"type":"string"},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_add_temp_rule","description":"Add a TTL-scoped ephemeral overlay rule (enforces Anti-Self-Lockout pins and never mutates permanent profile).","inputSchema":{"type":"object","required":["match_type","value","outbound"],"properties":{"match_type":{"type":"string","enum":["domain_exact","domain_suffix","domain_keyword","ip_cidr"]},"value":{"type":"string"},"outbound":{"type":"string"},"ttl_secs":{"type":"integer","default":60},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_create_isolated_proxy","description":"Spawn a TTL-scoped isolated local proxy port (127.0.0.1:0, HTTP CONNECT + SOCKS5) bound to a specific outbound without mutating global routes.","inputSchema":{"type":"object","properties":{"outbound":{"type":"string","default":"direct"},"ttl_secs":{"type":"integer","default":120},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_rollback","description":"Immediately roll back routing state to the latest or specified immutable snapshot.","inputSchema":{"type":"object","properties":{"snapshot_id":{"type":"string"},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_heal","description":"Run one-click self-healing connectivity escalation ladder (Direct -> UDP/QUIC -> TCP+TLS -> 443 Relay, Captive Portal, PMTU, DNS heal) with verified bidirectional probe proof.","inputSchema":{"type":"object","required":["target"],"properties":{"target":{"type":"string"},"timeout_ms":{"type":"integer","default":1500},"min_throughput_kbps":{"type":"integer","default":100},"candidates":{"type":"array","items":{"type":"object"}}}}},"#,
    r#"{"name":"flx_mesh_status","description":"Inspect zero-config universal Mesh sovereign identity, CGNAT virtual IP, end-state link truth, debounced interface state, exposed port ACL, and subnet routes.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_mesh_peers","description":"List all Mesh peers with sovereign identity, virtual IP, provider, verified link truth, and measured RTT.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_mesh_expose","description":"Expose a local service port on flx-mesh strictly guarded by PortExposureAcl (blocks high-risk ports like :17320 by default) and UntrustedExternal taint isolation.","inputSchema":{"type":"object","required":["port"],"properties":{"port":{"type":"integer","minimum":1,"maximum":65535},"allowed_peers":{"type":"array","items":{"type":"string"}},"label":{"type":"string"},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_intent_connect","description":"Request an AI intent-level connection (region/capability/QoS/medium/KEX/TTL) mapped safely to an isolated local proxy or ephemeral lease under Anti-Self-Lockout and Human preemption.","inputSchema":{"type":"object","required":["target"],"properties":{"target":{"type":"string"},"capability":{"type":"string"},"preferred_region":{"type":"string"},"max_latency_ms":{"type":"integer"},"ttl_secs":{"type":"integer","default":120},"preferred_medium":{"type":"string","enum":["ip_internet","quic_datagram","https_relay","local_near_field_mesh","delay_tolerant_dtn"]},"preferred_kex":{"type":"string","enum":["x25519","hybrid_x25519_ml_kem_768"]},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_liquid_status","description":"Inspect Liquid Mesh trust-circle topology status, share_egress policy, verified egress count, active pins, and hysteresis counters.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_liquid_route","description":"Solve the optimal per-destination QoS-aware path (local direct, peer single/multi-hop cascade, or upstream proxy) with explainable alternatives.","inputSchema":{"type":"object","required":["target"],"properties":{"target":{"type":"string"},"qos_class":{"type":"string","enum":["signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_stream","bulk","Signaling","RealtimeAv","SpatialSensor","ControlTunnel","DatabaseLongLived","ObjectStream","Bulk"]},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_preview","description":"Build a 100% plaintext-previewable, fail-closed sanitized sovereign.feedback.v1 payload and 3 zero-barrier submission channels (anonymous relay, pre-filled GitHub, pre-filled mailto). Never transmits over the network.","inputSchema":{"type":"object","required":["summary"],"properties":{"summary":{"type":"string"},"kind":{"type":"string","enum":["bug","feature","friction","crash"],"default":"bug"},"repro_steps":{"type":"array","items":{"type":"string"}},"error_code":{"type":"string"},"latency_ms":{"type":"integer"},"include_env":{"type":"boolean","default":true},"contact_optional":{"type":"string"},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_submit","description":"Submit or export a verified sanitized sovereign.feedback.v1 payload via dry-run, local-bundle, mailto, github-url, or anonymous-relay. Strictly enforces explicit user_consented=true and fail-closed redaction verification.","inputSchema":{"type":"object","required":["user_consented"],"properties":{"user_consented":{"type":"boolean"},"channel":{"type":"string","enum":["dry-run","local-bundle","mailto","github-url","anonymous-relay"],"default":"dry-run"},"summary":{"type":"string"},"kind":{"type":"string","enum":["bug","feature","friction","crash"]},"from_pending_crash":{"type":"boolean","default":false},"bundle_dir":{"type":"string"},"relay_url":{"type":"string"},"repro_steps":{"type":"array","items":{"type":"string"}},"error_code":{"type":"string"},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_crash_pending","description":"Read-only check for a pending minimal sanitized crash notice persisted across restarts for explicit user confirmation.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_crash_dismiss","description":"Dismiss and immediately delete any pending sanitized crash notice on disk.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_report_friction","description":"Record or inspect structured AI/CLI friction signals (route failures, timeouts, retries, capability gaps) in a strictly local bounded sanitized ring (<=256 entries, zero outbound traffic) for RSI clustering.","inputSchema":{"type":"object","properties":{"tool_or_cmd":{"type":"string"},"summary":{"type":"string"},"category":{"type":"string","enum":["route_failure","timeout","retry_burst","unexpected_error","human_preempted","capability_gap","other"]},"error_code":{"type":"string"},"latency_ms":{"type":"integer"},"retry_count":{"type":"integer"},"param_skeleton":{"type":"array","items":{"type":"string"}},"list_only":{"type":"boolean","default":false},"locale":{"type":"string"}}}}]"#,
);

/// Static JSON Schema definitions for the 21 native MCP tools exposed by `flxctl mcp`.
pub fn mcp_tool_definitions() -> Value {
    let mut tools: Value =
        serde_json::from_str(MCP_TOOLS_JSON).expect("valid static MCP tool definitions JSON");
    let shared: Value =
        serde_json::from_str(PLANE_QOS_TRUST_JSON).expect("valid shared MCP properties JSON");
    if let (Some(list), Some(shared_map)) = (tools.as_array_mut(), shared.as_object()) {
        for tool in list {
            let name = tool.get("name").and_then(Value::as_str).unwrap_or_default();
            if PLANE_TAGGED_TOOLS.contains(&name)
                && let Some(props) = tool
                    .get_mut("inputSchema")
                    .and_then(|s| s.get_mut("properties"))
                    .and_then(Value::as_object_mut)
            {
                for (k, v) in shared_map {
                    props.insert(k.clone(), v.clone());
                }
            }
        }
    }
    tools
}
