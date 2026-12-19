use serde_json::Value;

const PLANE_QOS_TRUST_JSON: &str = r#"{"client_plane":{"type":"string","enum":["ori","emo","flx","mgo","sen","user"]},"qos_class":{"type":"string","enum":["signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_stream","bulk"]},"trust":{"type":"string","enum":["trusted_user","untrusted_external"]}}"#;

const PLANE_TAGGED_TOOLS: &[&str] = &[
    "flx_add_temp_rule",
    "flx_create_isolated_proxy",
    "flx_heal",
    "flx_mesh_expose",
    "flx_intent_connect",
];

const SCHEMA_TOKENS: &[(&str, &str)] = &[
    ("~d", r#""default":"#),
    ("~M", r#""maximum":"#),
    ("~m", r#""minimum":"#),
    ("~b", r#""type":"boolean","#),
    ("~i", r#""type":"integer","#),
    ("~s", r#""type":"string","enum":["#),
    ("~A", r#"{"type":"array","items":{"type":"string"}}"#),
    ("~B", r#"{"type":"boolean"}"#),
    ("~G", r#"{"type":"integer"}"#),
    ("~S", r#"{"type":"string"}"#),
    ("~C", r#""circle_id":{"type":"string"}"#),
    ("~T", r#""timeout_ms":{"type":"integer","#),
    ("~E", r#""reason":{"type":"string"}"#),
    ("~L", r#""locale":{"type":"string"}"#),
    ("~N", r#"{"name":"flx_"#),
    ("~D", r#","description":""#),
    ("~I", r#""inputSchema":"#),
    ("~P", r#"],"properties":{"#),
    ("~R", r#"{"type":"object","required":["#),
    ("~O", r#"{"type":"object","properties":{"#),
];

const MCP_TOOLS_COMPACT: &str = concat!(
    r#"[~Nstatus"~DRead daemon status, mode, leases, and 2PC tx.",~I~O~L}}},~Nlist_nodes"~DList outbound nodes.",~I~O}}},~Nprobe_target"~DTCP probe"#,
    r#" host:port.",~I~R"host","port"~P"host":~S,"port":{~i~m1,~M65535},~T~d2000}}}},~Ndiagnose"~DDiagnose URL route and TCP reachabi"#,
    r#"lity.",~I~R"url"~P"url":~S,~T~d2000},~L}}},~Nswitch_mode"~DPropose/confirm 2PC mode switch.",~I~O"mode":{~s"rule","global","di"#,
    r#"rect"]},"confirm_tx_id":~S,~E}}},~Nselect_node"~DPropose 2PC primary outbound node.",~I~R"outbound"~P"outbound":~S,~E}}},~Nadd_temp_rule"~DA"#,
    r#"dd TTL ephemeral overlay rule.",~I~R"match_type","value","outbound"~P"match_type":{~s"domain_exact","domain_suffix","domain_keyword","ip_cid"#,
    r#"r"]},"value":~S,"outbound":~S,"ttl_secs":{~i~d60},~E}}},~Ncreate_isolated_proxy"~DSpawn TTL isolated loopback proxy.",~I~O"outbound":{"type""#,
    r#":"string",~d"direct"},"ttl_secs":{~i~d120},~E}}},~Nrollback"~DRoll back routing snapshot.",~I~O"snapshot_id":~S,~E}}},~Nheal"~DRun self-heal"#,
    r#"ing ladder.",~I~R"target"~P"target":~S,~T~d1500},"min_throughput_kbps":{~i~d100},"candidates":{"type":"array","items":{"type":"#,
    r#""object"}}}}},~Nmesh_status"~DInspect Mesh status and routes.",~I~O~L}}},~Nmesh_peers"~DList Mesh peers.",~I~O~L}}},~Nmesh_expose"~DExpose l"#,
    r#"ocal port on Mesh with ACL.",~I~R"port"~P"port":{~i~m1,~M65535},"allowed_peers":~A,"label":~S,~E}}},~Nintent_connec"#,
    r#"t"~DRequest intent isolated proxy or lease.",~I~R"target"~P"target":~S,"capability":~S,"preferred_region":~S,"max_latency_ms":~G,"ttl_secs":"#,
    r#"{~i~d120},"preferred_medium":{~s"ip_internet","quic_datagram","https_relay","local_near_field_mesh","delay_tolerant_dtn"]},"preferred_kex":{"#,
    r#"~s"x25519","hybrid_x25519_ml_kem_768"]},~E}}},~Nliquid_status"~DInspect Liquid Mesh status.",~I~O~L}}},~Nliquid_route"~DSolve QoS Liquid Mes"#,
    r#"h path.",~I~R"target"~P"target":~S,"qos_class":{~s"signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_"#,
    r#"stream","bulk","Signaling","RealtimeAv","SpatialSensor","ControlTunnel","DatabaseLongLived","ObjectStream","Bulk"]},~L}}},~Nfeedback_preview"#,
    r#""~DBuild sanitized feedback preview.",~I~R"summary"~P"summary":~S,"kind":{~s"bug","feature","friction","crash"],~d"bug"},"repro_steps":~A,"error_code":~S,"latency_ms":~G,"include_env":{~b~dtrue},"contact_optional":~S,~L}}},~Nfeedback_submit"~DSubmit/expor"#,
    r#"t sanitized feedback.",~I~R"user_consented"~P"user_consented":~B,"channel":{~s"dry-run","local-bundle","mailto","github-url","anonymous-rela"#,
    r#"y"],~d"dry-run"},"summary":~S,"kind":{~s"bug","feature","friction","crash"]},"from_pending_crash":{~b~dfalse},"bundle_dir":~S,"relay_url":~S"#,
    r#","repro_steps":~A,"error_code":~S,~L}}},~Nfeedback_crash_pending"~DCheck pending crash notice.",~I~O~L}}},~Nfeedbac"#,
    r#"k_crash_dismiss"~DDismiss pending crash notice.",~I~O~L}}},~Nfeedback_report_friction"~DRecord or list friction signals.",~I~O"tool_or_cmd":"#,
    r#"~S,"summary":~S,"category":{~s"route_failure","timeout","retry_burst","unexpected_error","human_preempted","capability_gap","other"]},"error"#,
    r#"_code":~S,"latency_ms":~G,"retry_count":~G,"param_skeleton":~A,"list_only":{~b~dfalse},~L}}},~Nl1_observability"~DR"#,
    r#"ead live L1 tunnel, connection, split-DNS, and EWMA failover observability.",~I~O~L}}},~Ncapture_waterfall"~DQuery captured HTTP/HTTPS water"#,
    r#"fall timings and privacy bypass state.",~I~O"limit":{~i~m1,~M500,~d50},"offset":{~i~m0,~d0},"host":~S,"method":~S,"status":{~i~m100,~M599},""#,
    r#"only_rewritten":~B,"only_bypassed":~B,~L}}},~Ncapture_rewrite_list"~DList active HTTP rewrite/mock rules and fail-closed privacy bypass post"#,
    r#"ure.",~I~O~L}}},~Ncapture_replay"~DReplay a captured request under strict SSRF guards and return real timings.",~I~R"entry_id"~P"entry_id":~"#,
    r#"S,~T~m500,~M30000,~d5000},~E,~L}}},~Ncapture_export_har"~DExport strictly redacted HAR 1.2 JSON (secrets/cookies/tokens replac"#,
    r#"ed with [REDACTED]).",~I~O"limit":{~i~m1,~M500,~d200},"host":~S,"entry_ids":~A,~L}}},~Nrules_list"~DList 5D routing rules, node policies, and service packs.",~I~O~L}}},~Nrules_test"~DDry-run URL/app routing and split-DNS decision.",~I~R"target"~P"target":~S,"app":~S,"app_ancestors":~A,"port":{~i~m1,~M65535},"path":~S,"node_name":~S,~C,~L}}},~Nrules_draft"~DValidate/preview a natural-language or structured routing rule draft without mutating rules.",~I~O"prompt":~S,"condition":{"type":"object"},"outbound":~S,"note":~S,"executable_name":~S,"include_child_processes":~B,~L}}},~Ngeo_status"~DInspect GeoIP/GeoSite pack version, SHA-256, counts, and optional domain/IP lookup.",~I~O"query_domain":~S,"query_ip":~S,~L}}},~Ndns_explain_split"~DExplain split-DNS routing, .flx MagicDNS circle isolation, and anti-poisoning checks.",~I~R"domain"~P"domain":~S,~C,"answer_ips":~A,~L}}},~Ndns_cache_stats"~DRead split-DNS cache, poison-block, and MagicDNS circle statistics.",~I~O~L}}},~Nroute_evolve_status"~DInspect self-evolving route preferences, scores, and anti-censorship ladder tiers.",~I~O"limit":{~i~m1,~M256,~d50},"target":~S,~L}}},~Nroute_evolve_reset"~DReset self-evolving route preferences for one or all targets.",~I~O"target":~S,~E,~L}}},~Nconn_timeline"~DQuery grouped live connection timeline and counts.",~I~O"group_by":{~s"app","process","domain","none"]},"filter":{~s"all","slow","blocked","proxy","direct"]},"limit":{~i~m1,~M512,~d100},~L}}},~Nconn_diagnose"~DDiagnose a live flow or host/process with verdict and zero-YAML rule suggestion.",~I~O"id":~S,"host":~S,"process_name":~S,~L}}}]"#,
);

/// Pass-through MCP tool dispatch table: `(tool_name, rpc_method, mode)` where
/// mode `0` = empty `{}`, `1` = raw `args`, `2` = `with_ai_actor(args)`.
pub(crate) const MCP_SIMPLE_ROUTES: &[(&str, &str, u8)] = &[
    ("flx_status", "status", 0),
    ("flx_list_nodes", "nodes.list", 0),
    ("flx_diagnose", "diagnose", 1),
    ("flx_select_node", "node.select", 2),
    ("flx_create_isolated_proxy", "isolated_proxy.create", 2),
    ("flx_rollback", "rollback", 2),
    ("flx_heal", "heal.run", 2),
    ("flx_mesh_status", "mesh.status", 0),
    ("flx_mesh_peers", "mesh.peers", 0),
    ("flx_mesh_expose", "mesh.expose", 2),
    ("flx_intent_connect", "intent.connect", 2),
    ("flx_liquid_status", "liquid.status", 0),
    ("flx_feedback_preview", "feedback.preview", 2),
    ("flx_feedback_crash_pending", "feedback.crash_pending", 2),
    ("flx_feedback_crash_dismiss", "feedback.crash_dismiss", 2),
    (
        "flx_feedback_report_friction",
        "feedback.report_friction",
        2,
    ),
    ("flx_l1_observability", "l1.observability", 0),
    ("flx_capture_waterfall", "capture.waterfall", 1),
    ("flx_capture_rewrite_list", "capture.rewrite_list", 0),
    ("flx_capture_replay", "capture.replay", 2),
    ("flx_capture_export_har", "capture.export_har", 1),
    ("flx_rules_list", "rules.list", 0),
    ("flx_rules_test", "rules.test", 1),
    ("flx_rules_draft", "rules.draft", 2),
    ("flx_geo_status", "rules.geosite_status", 1),
    ("flx_dns_explain_split", "dns.explain_split", 1),
    ("flx_dns_cache_stats", "dns.cache_stats", 0),
    ("flx_route_evolve_status", "route.evolve_status", 1),
    ("flx_route_evolve_reset", "route.evolve_reset", 2),
    ("flx_conn_timeline", "conn.timeline", 1),
    ("flx_conn_diagnose", "conn.diagnose", 1),
];

#[inline(never)]
fn expand_schema(compact: &str) -> String {
    let mut s = compact.to_string();
    for &(tok, rep) in SCHEMA_TOKENS {
        s = s.replace(tok, rep);
    }
    s
}

/// Static JSON Schema definitions for the 36 native MCP tools exposed by `flxctl mcp`.
#[inline(never)]
pub fn mcp_tool_definitions() -> Value {
    let expanded = expand_schema(MCP_TOOLS_COMPACT);
    let mut tools: Value =
        serde_json::from_str(&expanded).expect("valid static MCP tool definitions JSON");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_schema_expands_all_36_tools_with_plane_fields() {
        let defs = mcp_tool_definitions();
        let arr = defs.as_array().expect("tools array");
        assert_eq!(arr.len(), 36);
        for name in PLANE_TAGGED_TOOLS {
            let tool = arr
                .iter()
                .find(|t| t["name"] == *name)
                .unwrap_or_else(|| panic!("missing tool {name}"));
            let props = tool["inputSchema"]["properties"].as_object().unwrap();
            assert!(props.contains_key("client_plane"));
            assert!(props.contains_key("qos_class"));
            assert!(props.contains_key("trust"));
        }
    }
}
