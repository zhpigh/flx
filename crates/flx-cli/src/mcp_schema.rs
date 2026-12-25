//! Static JSON Schema definitions for all 62 V1 native MCP capabilities exposed by
//! `flx mcp` / `flxctl mcp` (stdio & HTTP), aligned 1-to-1 with `flx-design.html` L2363–2465.

use flx_core::cjson as json;
use serde_json::Value;

use crate::mcp_policy::{RiskLevel, lookup_tool_meta};
use crate::mcp_tools_ext::MCP_TOOLS_COMPACT_EXT;
pub(crate) use crate::mcp_tools_ext::lookup_mcp_simple_route;

const PLANE_QOS_TRUST_JSON: &str = r#"{"client_plane":{"type":"string","enum":["ori","emo","flx","mgo","sen","user"]},"qos_class":{"type":"string","enum":["signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_stream","bulk"]},"trust":{"type":"string","enum":["trusted_user","untrusted_external"]}}"#;

const PLANE_TAGGED_TOOLS: &[&str] = &[
    "flx_rules_temp_add",
    "flx_isolated_proxy_create",
    "flx_heal",
    "flx_mesh_expose",
    "flx_intent_connect",
];

const SCHEMA_TOKENS_STR: &str = r##"~X	"]},"
~W	proxy
~V	id~2
~U	virtual 
~Q	enabled~
~K	"host~2"
~J	capture
~H	ability
~F	latency
~z	 with
~y	confi
~x	"~DRe
~w	"~P"
~v	":{"type":"
~u	 subscrip~6
~t	feedback
~r	":~B,
~q	rule
~p	~1R"
~o	 or 
~n	"ttl_secs":{~i~
~l	~1O~0
~k	domain
~j	direct
~h	status
~g	outbound
~f	_list"~DList 
~e	 preference
~c	~E,~0
~a	 routing
~9	~1O"
~8	~1R"target"~P"target~2
~7	_status"~DInspect 
~6	tion
~5	":{~s"
~4	":{~i~m1,~M
~3	 and 
~2	":~S,
~1	.",~I~
~0	~L}}},~N
~d	"default":
~M	"maximum":
~m	"minimum":
~b	"type":"boolean",
~i	"type":"integer",
~s	"type":"string","enum":[
~A	{"type":"array","items":{"type":"string"}}
~B	{"type":"boolean"}
~G	{"type":"integer"}
~S	{"type":"string"}
~C	"circle_id":{"type":"string"}
~T	"timeout_ms":{"type":"integer",
~E	"reason":{"type":"string"}
~L	"locale":{"type":"string"}
~N	{"name":"flx_
~D	,"description":"
~I	"inputSchema":
~P	],"properties":{
~R	{"type":"object","required":[
~O	{"type":"object","properties":{"##;

/// Compact schema JSON array for Groups 1–3 (proxy 13 + rules 10 + diag 10 = 33 tools).
const MCP_TOOLS_COMPACT_CORE: &str = r##"[~N~h~xad daemon ~h,~a mode, active exit, leases,~3pending 2PC tx~lsub~fall~us~z remaining quota, expiry,~3last refresh ~h~lsub_add"~DImport a Clash/Shadowrocket/Base64~u~onode share link~purl~wurl~2"name~2"fetch_via~5auto","~j","~W"],~d"auto"},"user_agent~5flx","clash","shadowrocket"],~d"flx"},~0sub_refresh"~DHot-refresh one~oall~us~zout dropping active connec~6s~9~V"fetch_via~5auto","~j","~W~Xuser_agent~5flx","clash","shadowrocket"]},~0sub_remove~xmove a~u~3its nodes~pid~w~V"~yrm~r"dry_run~r~cnodes~fall available ~g nodes, groups,~3latest measured ~F~9region~2"sort~5~F","name"]}}}},~Nnodes_test"~DConcurrently probe real handshake ~F for all~oone node (zero fake 0ms)~9node~2~T~d3000},~0nodes_select"~DPropose 2PC primary ~g node~ostrategy group switch~9~g~2"node_~V~cmode_set"~DPropose~o~yrm 2PC~a mode switch (~q/global/~j)~9mode~5~q","global","~j~X~yrm_tx_~V~cdiagnose_tcp~xal TCP reach~H~3handshake ~F probe for host:port~9target~2~Kport~465535},~T~d2000},~0heal"~DRun anti-censorship self-healing ladder~3recover connectivity~8~T~d1500},"min_throughput_kbps":{~i~d100},"candidates~varray","items~vobject"}}}}},~Nroute_evolve~7self-evolving route~es, scores,~3anti-censorship ladder tiers~9limit~4256,~d50},"target~2~0route_evolve_reset~xset self-evolving route~es for one~oall targets~9target~2~c~qs~f5D~a ~qs, node policies,~3built-in service packs~l~qs_test"~DDry-run URL/~k/app~a~3split-DNS decision~8"app~2"app_ancestors":~A,"port~465535},"path~2"node_name~2~C,~0~qs_draft"~DValidate/preview a natural-language~ostructured~a ~q draft~zout mutating ~qs~9prompt~2"condi~6~vobject"},"~g~2"note~2"executable_name~2"include_child_processes~r~0~qs_set"~DCreate~oupdate a persistent~a ~q~3op~6ally disconnect affected flows~9ac~6~2"~V"condi~6~vobject"},"~g~2"~Qr"note~2~c~qs_delete"~DDelete a persistent~a ~q by ID~z immediate hot reload~pid~w~V~c~qs_temp_add"~DAdd a TTL ephemeral overlay ~q that expires automatically~pmatch_type","value","~g~wmatch_type~5~k_exact","~k_suffix","~k_keyword","ip_cidr~Xvalue~2"~g~2~nd60},~E}}},~Nconn_quick_~q"~DCreate a hot-reloaded ~q ~jly from a live connec~6~odiagnosis verdict~pac~6~w~k~2~Kprocess_name~2"ac~6~5~j","~W","block"]},~cdns_geo~7GeoIP/GeoSite pack version, SHA-256, counts,~3op~6al ~k/IP lookup~9query_~k~2"query_ip~2~0dns_explain_split"~DExplain split-DNS~a, .flx MagicDNS circle isola~6,~3anti-poisoning checks~p~k~w~k~2~C,"answer_ips":~A,~0dns_stats~xad split-DNS cache, poison-block,~3MagicDNS circle statistics~ldiagnose"~DDiagnose URL route decision~3real TCP reach~H~purl~wurl~2~T~d2000},~0conn_timeline"~DQuery grouped live connec~6 timeline~3aggregate counts~9group_by~5app","process","~k","none~Xfilter~5all","slow","blocked","~W","~j~Xlimit~4512,~d100},~0conn_diagnose"~DDiagnose a live flow~ohost/process~z verdict~3zero-YAML ~q sugges~6~9~V~Kprocess_name~2~0l1_observ~H~xad live L1 tunnel, connec~6, split-DNS,~3EWMA failover observ~H~l~J_waterfall"~DQuery ~Jd HTTP/HTTPS waterfall timings~3privacy bypass state~9limit~4500,~d50},"offset":{~i~m0,~d0},~Kmethod~2"~h":{~i~m100,~M599},"only_rewritten~r"only_bypassed~r~0~J_rewrite~factive HTTP rewrite/mock ~qs~3fail-closed privacy bypass posture~l~J_rewrite_set"~DAdd~otoggle HTTP rewrite/mock ~qs (sensitive ~ks remain strictly bypassed)~9ac~6~2"~V~Kpath_prefix~2"~Qr~c~J_replay~xplay a ~Jd request under strict SSRF guards~3return real timings~pentry_id~wentry_~V~T~m500,~M30000,~d5000},~c~J_export_har"~DExport strictly redacted HAR 1.2 JSON (secrets/cookies/tokens replaced~z [REDACTED])~9limit~4500,~d200},~Kentry_ids":~A,~0isolated_~W_create"~DSpawn TTL isolated loopback ~W~zout touching OS system ~W~9~g~vstring",~d"~j"},~nd120},~E}}}]"##;

#[inline(never)]
fn expand_schema(compact: &str) -> String {
    let mut s = compact.to_string();
    for line in SCHEMA_TOKENS_STR.split('\n') {
        if let Some((tok, rep)) = line.split_once('\t') {
            s = s.replace(tok, rep);
        }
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
