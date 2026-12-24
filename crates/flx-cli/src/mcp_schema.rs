//! Static JSON Schema definitions for all 62 V1 native MCP capabilities exposed by
//! `flx mcp` / `flxctl mcp` (stdio & HTTP), aligned 1-to-1 with `flx-design.html` L2363–2465.

use serde_json::{Value, json};

use crate::mcp_policy::{RiskLevel, lookup_tool_meta};
pub(crate) use crate::mcp_tools_ext::MCP_SIMPLE_ROUTES;
use crate::mcp_tools_ext::MCP_TOOLS_COMPACT_EXT;

const PLANE_QOS_TRUST_JSON: &str = r#"{"client_plane":{"type":"string","enum":["ori","emo","flx","mgo","sen","user"]},"qos_class":{"type":"string","enum":["signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_stream","bulk"]},"trust":{"type":"string","enum":["trusted_user","untrusted_external"]}}"#;

const PLANE_TAGGED_TOOLS: &[&str] = &[
    "flx_rules_temp_add",
    "flx_isolated_proxy_create",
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

/// Compact schema JSON array for Groups 1–3 (proxy 13 + rules 10 + diag 10 = 33 tools).
const MCP_TOOLS_COMPACT_CORE: &str = concat!(
    // Group 1: proxy (13)
    r#"[~Nstatus"~DRead daemon status, routing mode, active exit, leases, and pending 2PC tx.",~I~O~L}}},~Nsub_list"~DList all subscriptions with remaining quota, expiry, and last refresh status.",~I~O~L}}},~Nsub_add"~DImport a Clash/Shadowrocket/Base64 subscription or node share link.",~I~R"url"~P"url":~S,"name":~S,"fetch_via":{~s"auto","direct","proxy"],~d"auto"},"user_agent":{~s"flx","clash","shadowrocket"],~d"flx"},~L}}},~Nsub_refresh"~DHot-refresh one or all subscriptions without dropping active connections.",~I~O"id":~S,"fetch_via":{~s"auto","direct","proxy"]},"user_agent":{~s"flx","clash","shadowrocket"]},~L}}},~Nsub_remove"~DRemove a subscription and its nodes.",~I~R"id"~P"id":~S,"confirm":~B,"dry_run":~B,~E,~L}}},~Nnodes_list"~DList all available outbound nodes, groups, and latest measured latency.",~I~O"region":~S,"sort":{~s"latency","name"]}}}},~Nnodes_test"~DConcurrently probe real handshake latency for all or one node (zero fake 0ms).",~I~O"node":~S,~T~d3000},~L}}},~Nnodes_select"~DPropose 2PC primary outbound node or strategy group switch.",~I~O"outbound":~S,"node_id":~S,~E,~L}}},~Nmode_set"~DPropose or confirm 2PC routing mode switch (rule/global/direct).",~I~O"mode":{~s"rule","global","direct"]},"confirm_tx_id":~S,~E,~L}}},~Ndiagnose_tcp"~DReal TCP reachability and handshake latency probe for host:port.",~I~O"target":~S,"host":~S,"port":{~i~m1,~M65535},~T~d2000},~L}}},~Nheal"~DRun anti-censorship self-healing ladder and recover connectivity.",~I~R"target"~P"target":~S,~T~d1500},"min_throughput_kbps":{~i~d100},"candidates":{"type":"array","items":{"type":"object"}}}}},~Nroute_evolve_status"~DInspect self-evolving route preferences, scores, and anti-censorship ladder tiers.",~I~O"limit":{~i~m1,~M256,~d50},"target":~S,~L}}},~Nroute_evolve_reset"~DReset self-evolving route preferences for one or all targets.",~I~O"target":~S,~E,~L}}}"#,
    // Group 2: rules (10)
    r#",~Nrules_list"~DList 5D routing rules, node policies, and built-in service packs.",~I~O~L}}},~Nrules_test"~DDry-run URL/domain/app routing and split-DNS decision.",~I~R"target"~P"target":~S,"app":~S,"app_ancestors":~A,"port":{~i~m1,~M65535},"path":~S,"node_name":~S,~C,~L}}},~Nrules_draft"~DValidate/preview a natural-language or structured routing rule draft without mutating rules.",~I~O"prompt":~S,"condition":{"type":"object"},"outbound":~S,"note":~S,"executable_name":~S,"include_child_processes":~B,~L}}},~Nrules_set"~DCreate or update a persistent routing rule and optionally disconnect affected flows.",~I~O"action":~S,"id":~S,"condition":{"type":"object"},"outbound":~S,"enabled":~B,"note":~S,~E,~L}}},~Nrules_delete"~DDelete a persistent routing rule by ID with immediate hot reload.",~I~R"id"~P"id":~S,~E,~L}}},~Nrules_temp_add"~DAdd a TTL ephemeral overlay rule that expires automatically.",~I~R"match_type","value","outbound"~P"match_type":{~s"domain_exact","domain_suffix","domain_keyword","ip_cidr"]},"value":~S,"outbound":~S,"ttl_secs":{~i~d60},~E}}},~Nconn_quick_rule"~DCreate a hot-reloaded rule directly from a live connection or diagnosis verdict.",~I~R"action"~P"domain":~S,"host":~S,"process_name":~S,"action":{~s"direct","proxy","block"]},~E,~L}}},~Ndns_geo_status"~DInspect GeoIP/GeoSite pack version, SHA-256, counts, and optional domain/IP lookup.",~I~O"query_domain":~S,"query_ip":~S,~L}}},~Ndns_explain_split"~DExplain split-DNS routing, .flx MagicDNS circle isolation, and anti-poisoning checks.",~I~R"domain"~P"domain":~S,~C,"answer_ips":~A,~L}}},~Ndns_stats"~DRead split-DNS cache, poison-block, and MagicDNS circle statistics.",~I~O~L}}}"#,
    // Group 3: diag (10)
    r#",~Ndiagnose"~DDiagnose URL route decision and real TCP reachability.",~I~R"url"~P"url":~S,~T~d2000},~L}}},~Nconn_timeline"~DQuery grouped live connection timeline and aggregate counts.",~I~O"group_by":{~s"app","process","domain","none"]},"filter":{~s"all","slow","blocked","proxy","direct"]},"limit":{~i~m1,~M512,~d100},~L}}},~Nconn_diagnose"~DDiagnose a live flow or host/process with verdict and zero-YAML rule suggestion.",~I~O"id":~S,"host":~S,"process_name":~S,~L}}},~Nl1_observability"~DRead live L1 tunnel, connection, split-DNS, and EWMA failover observability.",~I~O~L}}},~Ncapture_waterfall"~DQuery captured HTTP/HTTPS waterfall timings and privacy bypass state.",~I~O"limit":{~i~m1,~M500,~d50},"offset":{~i~m0,~d0},"host":~S,"method":~S,"status":{~i~m100,~M599},"only_rewritten":~B,"only_bypassed":~B,~L}}},~Ncapture_rewrite_list"~DList active HTTP rewrite/mock rules and fail-closed privacy bypass posture.",~I~O~L}}},~Ncapture_rewrite_set"~DAdd or toggle HTTP rewrite/mock rules (sensitive domains remain strictly bypassed).",~I~O"action":~S,"id":~S,"host":~S,"path_prefix":~S,"enabled":~B,~E,~L}}},~Ncapture_replay"~DReplay a captured request under strict SSRF guards and return real timings.",~I~R"entry_id"~P"entry_id":~S,~T~m500,~M30000,~d5000},~E,~L}}},~Ncapture_export_har"~DExport strictly redacted HAR 1.2 JSON (secrets/cookies/tokens replaced with [REDACTED]).",~I~O"limit":{~i~m1,~M500,~d200},"host":~S,"entry_ids":~A,~L}}},~Nisolated_proxy_create"~DSpawn TTL isolated loopback proxy without touching OS system proxy.",~I~O"outbound":{"type":"string",~d"direct"},"ttl_secs":{~i~d120},~E}}}]"#,
);

#[inline(never)]
fn expand_schema(compact: &str) -> String {
    let mut s = compact.to_string();
    for &(tok, rep) in SCHEMA_TOKENS {
        s = s.replace(tok, rep);
    }
    s
}

/// Static JSON Schema definitions for all **62** native MCP tools exposed by `flx mcp`.
#[inline(never)]
pub fn mcp_tool_definitions() -> Value {
    let core_json = expand_schema(MCP_TOOLS_COMPACT_CORE);
    let ext_json = expand_schema(MCP_TOOLS_COMPACT_EXT);
    let mut tools: Vec<Value> =
        serde_json::from_str(&core_json).expect("valid core MCP tool definitions JSON");
    let ext_tools: Vec<Value> =
        serde_json::from_str(&ext_json).expect("valid ext MCP tool definitions JSON");
    tools.extend(ext_tools);

    let shared: Value =
        serde_json::from_str(PLANE_QOS_TRUST_JSON).expect("valid shared MCP properties JSON");
    if let Some(shared_map) = shared.as_object() {
        for tool in &mut tools {
            let name = tool
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if PLANE_TAGGED_TOOLS.contains(&name.as_str())
                && let Some(props) = tool
                    .get_mut("inputSchema")
                    .and_then(|s| s.get_mut("properties"))
                    .and_then(Value::as_object_mut)
            {
                for (k, v) in shared_map {
                    props.insert(k.clone(), v.clone());
                }
            }
            if let Some(meta) = lookup_tool_meta(&name)
                && let Some(obj) = tool.as_object_mut()
            {
                obj.insert(
                    "annotations".to_string(),
                    json!({
                        "group": meta.group,
                        "riskLevel": meta.risk.as_str(),
                        "defaultEnabled": meta.default_enabled,
                        "readOnlyHint": meta.risk == RiskLevel::Read,
                        "destructiveHint": meta.risk == RiskLevel::Danger,
                        "v2Ready": meta.v2_ready,
                    }),
                );
            }
        }
    }
    Value::Array(tools)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::mcp_policy::TOOL_CATALOG_META;

    use super::*;

    #[test]
    fn mcp_schema_expands_all_62_tools_matching_catalog_and_plane_fields() {
        let defs = mcp_tool_definitions();
        let arr = defs.as_array().expect("tools array");
        assert_eq!(arr.len(), 62);
        let names: HashSet<&str> = arr
            .iter()
            .map(|t| t["name"].as_str().expect("tool name"))
            .collect();
        assert_eq!(names.len(), 62);
        for meta in TOOL_CATALOG_META {
            let tool = arr
                .iter()
                .find(|t| t["name"] == meta.id)
                .unwrap_or_else(|| panic!("missing tool {}", meta.id));
            assert_eq!(tool["annotations"]["group"], meta.group);
            assert_eq!(tool["annotations"]["riskLevel"], meta.risk.as_str());
            assert_eq!(tool["annotations"]["v2Ready"], meta.v2_ready);
        }
        for name in PLANE_TAGGED_TOOLS {
            let tool = arr
                .iter()
                .find(|t| t["name"] == *name)
                .unwrap_or_else(|| panic!("missing plane-tagged tool {name}"));
            let props = tool["inputSchema"]["properties"].as_object().unwrap();
            assert!(props.contains_key("client_plane"));
            assert!(props.contains_key("qos_class"));
            assert!(props.contains_key("trust"));
        }
    }
}
