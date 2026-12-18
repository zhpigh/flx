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
    r#"[{"name":"flx_status","description":"Read daemon status, mode, leases, and 2PC tx.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_list_nodes","description":"List outbound nodes.","inputSchema":{"type":"object","properties":{}}},"#,
    r#"{"name":"flx_probe_target","description":"TCP probe host:port.","inputSchema":{"type":"object","required":["host","port"],"properties":{"host":{"type":"string"},"port":{"type":"integer","minimum":1,"maximum":65535},"timeout_ms":{"type":"integer","default":2000}}}},"#,
    r#"{"name":"flx_diagnose","description":"Diagnose URL route and TCP reachability.","inputSchema":{"type":"object","required":["url"],"properties":{"url":{"type":"string"},"timeout_ms":{"type":"integer","default":2000},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_switch_mode","description":"Propose/confirm 2PC mode switch.","inputSchema":{"type":"object","properties":{"mode":{"type":"string","enum":["rule","global","direct"]},"confirm_tx_id":{"type":"string"},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_select_node","description":"Propose 2PC primary outbound node.","inputSchema":{"type":"object","required":["outbound"],"properties":{"outbound":{"type":"string"},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_add_temp_rule","description":"Add TTL ephemeral overlay rule.","inputSchema":{"type":"object","required":["match_type","value","outbound"],"properties":{"match_type":{"type":"string","enum":["domain_exact","domain_suffix","domain_keyword","ip_cidr"]},"value":{"type":"string"},"outbound":{"type":"string"},"ttl_secs":{"type":"integer","default":60},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_create_isolated_proxy","description":"Spawn TTL isolated loopback proxy.","inputSchema":{"type":"object","properties":{"outbound":{"type":"string","default":"direct"},"ttl_secs":{"type":"integer","default":120},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_rollback","description":"Roll back routing snapshot.","inputSchema":{"type":"object","properties":{"snapshot_id":{"type":"string"},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_heal","description":"Run self-healing ladder.","inputSchema":{"type":"object","required":["target"],"properties":{"target":{"type":"string"},"timeout_ms":{"type":"integer","default":1500},"min_throughput_kbps":{"type":"integer","default":100},"candidates":{"type":"array","items":{"type":"object"}}}}},"#,
    r#"{"name":"flx_mesh_status","description":"Inspect Mesh status and routes.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_mesh_peers","description":"List Mesh peers.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_mesh_expose","description":"Expose local port on Mesh with ACL.","inputSchema":{"type":"object","required":["port"],"properties":{"port":{"type":"integer","minimum":1,"maximum":65535},"allowed_peers":{"type":"array","items":{"type":"string"}},"label":{"type":"string"},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_intent_connect","description":"Request intent isolated proxy or lease.","inputSchema":{"type":"object","required":["target"],"properties":{"target":{"type":"string"},"capability":{"type":"string"},"preferred_region":{"type":"string"},"max_latency_ms":{"type":"integer"},"ttl_secs":{"type":"integer","default":120},"preferred_medium":{"type":"string","enum":["ip_internet","quic_datagram","https_relay","local_near_field_mesh","delay_tolerant_dtn"]},"preferred_kex":{"type":"string","enum":["x25519","hybrid_x25519_ml_kem_768"]},"reason":{"type":"string"}}}},"#,
    r#"{"name":"flx_liquid_status","description":"Inspect Liquid Mesh status.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_liquid_route","description":"Solve QoS Liquid Mesh path.","inputSchema":{"type":"object","required":["target"],"properties":{"target":{"type":"string"},"qos_class":{"type":"string","enum":["signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_stream","bulk","Signaling","RealtimeAv","SpatialSensor","ControlTunnel","DatabaseLongLived","ObjectStream","Bulk"]},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_preview","description":"Build sanitized feedback preview.","inputSchema":{"type":"object","required":["summary"],"properties":{"summary":{"type":"string"},"kind":{"type":"string","enum":["bug","feature","friction","crash"],"default":"bug"},"repro_steps":{"type":"array","items":{"type":"string"}},"error_code":{"type":"string"},"latency_ms":{"type":"integer"},"include_env":{"type":"boolean","default":true},"contact_optional":{"type":"string"},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_submit","description":"Submit/export sanitized feedback.","inputSchema":{"type":"object","required":["user_consented"],"properties":{"user_consented":{"type":"boolean"},"channel":{"type":"string","enum":["dry-run","local-bundle","mailto","github-url","anonymous-relay"],"default":"dry-run"},"summary":{"type":"string"},"kind":{"type":"string","enum":["bug","feature","friction","crash"]},"from_pending_crash":{"type":"boolean","default":false},"bundle_dir":{"type":"string"},"relay_url":{"type":"string"},"repro_steps":{"type":"array","items":{"type":"string"}},"error_code":{"type":"string"},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_crash_pending","description":"Check pending crash notice.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_crash_dismiss","description":"Dismiss pending crash notice.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_feedback_report_friction","description":"Record or list friction signals.","inputSchema":{"type":"object","properties":{"tool_or_cmd":{"type":"string"},"summary":{"type":"string"},"category":{"type":"string","enum":["route_failure","timeout","retry_burst","unexpected_error","human_preempted","capability_gap","other"]},"error_code":{"type":"string"},"latency_ms":{"type":"integer"},"retry_count":{"type":"integer"},"param_skeleton":{"type":"array","items":{"type":"string"}},"list_only":{"type":"boolean","default":false},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_l1_observability","description":"Read live L1 tunnel, connection, split-DNS, and EWMA failover observability.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_capture_waterfall","description":"Query captured HTTP/HTTPS waterfall timings and privacy bypass state.","inputSchema":{"type":"object","properties":{"limit":{"type":"integer","minimum":1,"maximum":500,"default":50},"offset":{"type":"integer","minimum":0,"default":0},"host":{"type":"string"},"method":{"type":"string"},"status":{"type":"integer","minimum":100,"maximum":599},"only_rewritten":{"type":"boolean"},"only_bypassed":{"type":"boolean"},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_capture_rewrite_list","description":"List active HTTP rewrite/mock rules and fail-closed privacy bypass posture.","inputSchema":{"type":"object","properties":{"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_capture_replay","description":"Replay a captured request under strict SSRF guards and return real timings.","inputSchema":{"type":"object","required":["entry_id"],"properties":{"entry_id":{"type":"string"},"timeout_ms":{"type":"integer","minimum":500,"maximum":30000,"default":5000},"reason":{"type":"string"},"locale":{"type":"string"}}}},"#,
    r#"{"name":"flx_capture_export_har","description":"Export strictly redacted HAR 1.2 JSON (secrets/cookies/tokens replaced with [REDACTED]).","inputSchema":{"type":"object","properties":{"limit":{"type":"integer","minimum":1,"maximum":500,"default":200},"host":{"type":"string"},"entry_ids":{"type":"array","items":{"type":"string"}},"locale":{"type":"string"}}}}]"#,
);

/// Static JSON Schema definitions for the 26 native MCP tools exposed by `flxctl mcp`.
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
