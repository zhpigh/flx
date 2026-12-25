//! Extended MCP tool definitions (Groups 4–7: mesh, sys, settings, feedback = 29 tools)
//! combined with `mcp_schema.rs` (Groups 1–3: proxy, rules, diag = 33 tools) for all 62 V1 capabilities.

/// Compact schema JSON array for Groups 4–7 (29 tools).
pub(crate) const MCP_TOOLS_COMPACT_EXT: &str = r##"[~Nmesh~7~ULAN mesh ~h, local ~UIP,~3encrypted routes~lmesh_peers"~DList paired mesh devices, online ~h,~3~j/relay paths~lmesh_pair_code"~DGenerate one-time pairing code/URI for adding a device to the mesh~9relay~2~nm30,~M3600,~d300},~0mesh_path_probe"~DProbe UDP hole-punching~3~j vs relay path quality for a mesh peer~ppeer_id~wpeer_~V~C,"~j_addr~2"relay_addr~2"probe_rounds~410,~d3},~0mesh_expose"~DExpose local port on ~ULAN mesh under strict ACL protec~6~pport~wport~465535},"allowed_peers":~A,"label~2~E}}},~Ncircle~f~ULAN circles, subnets,~3shared exit devices~lcircle_exit_failover"~DSwitch~ofailover shared exit node for a ~ULAN circle~pcircle_id"~P~C,"requester_peer_~V"ac~6~5~h","resolve","register","revoke","set_health~Xpeer_~V"mode~2"priority":~G,"healthy~r"rtt_ms":~G,~0intent_connect~xquest intent-based isolated ~W~oencrypted path lease~8"cap~H~2"preferred_region~2"max_~F_ms":~G,~nd120},"preferred_medium~5ip_internet","quic_datagram","https_relay","local_near_field_mesh","delay_tolerant_dtn~Xpreferred_kex~5x25519","hybrid_x25519_ml_kem_768"]},~E}}},~Nliquid~7Liquid Mesh multipath quality~3cooperative exit ~h~lliquid_route"~DSolve QoS-aware Liquid Mesh optimal transport path~8"qos_class~5signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_stream","bulk","Signaling","RealtimeAv","SpatialSensor","ControlTunnel","DatabaseLongLived","ObjectStream","Bulk"]},~0script_run"~DRun~odry-run a sandboxed orchestra~6 script~z rollback protec~6~pcode~wlang~5js","py","sh"],~d"js"},"code~2"dry_run":{~b~dtrue},~csys~W_set"~DEnable~odisable OS system ~W takeover~z 10s anti-lockout rollback~p~Qw~Qr~ctun_set"~DEnable~odisable transparent ~UNIC (TUN) takeover~z self-heal~p~Qw~Qr~crollback"~DRoll back immediately to the previous safe~a snapshot~9snapshot_~V~E}}},~Naudit_list"~DQuery sanitized audit log entries (filterable by actor/risk/keyword)~9actor_kind~5human","ai","system~Xlimit~4500,~d50},"keyword~2~0audit_undo"~DUndo a reversible ~ygura~6 muta~6 by transac~6 ID~ptx_id~wtx_~V~chelp"~DList flx CLI subcommands, MCP cap~H catalog,~3usage reference~9topic~2~0~yg_schema~xad all ~ygurable~e keys, types, ranges,~3defaults~9query~2"kind~2"limit~4256,~d100},~0~yg_get~xad all~oa specific ~ygura~6 value (secrets automatically redacted)~9key~2~0~yg_set"~DModify general/advanced~e (audited, undoable; AI cannot elevate permission ceiling)~pkey","value~wkey~2"value":{},"~yrm~r~c~yg_reset~xset applica~6~es to defaults while preserving~us, nodes,~3mesh peers~9key~2"~yrm~r~cpermissions~7real-time OS system permission grant ~h~lbrain_~h"~D[v2-ready] Inspect AI brain primary model, slots,~3~h (never exposes plaintext keys)~lbrain_set_primary"~D[v2-ready] Switch primary AI brain engine~oper-scene model~e~pengine_id~wengine_~V"model~2"scene~2~c~t_preview"~DBuild sanitized diagnostics ~t preview (strips secrets~3traffic payloads)~psummary~wsummary~2"kind~5bug","feature","fric~6","crash"],~d"bug"},"repro_steps":~A,"error_code~2"~F_ms":~G,"include_env":{~b~dtrue},"contact_op~6al~2~0~t_submit"~DSubmit~oexport sanitized ~t bundle~z explicit user consent~puser_consented~wuser_consented~r"channel~5dry-run","local-bundle","mailto","github-url","anonymous-relay"],~d"dry-run"},"summary~2"kind~5bug","feature","fric~6","crash~Xfrom_pending_crash":{~b~dfalse},"bundle_dir~2"relay_url~2"repro_steps":~A,"error_code~2~0~t_crash_pending"~DCheck pending crash report notice~l~t_crash_dismiss"~DDismiss pending crash report notice~l~t_fric~6~xcord~oquery UX fric~6 signals for continuous improvement~9tool_or_cmd~2"summary~2"category~5route_failure","timeout","retry_burst","unexpected_error","human_preempted","cap~H_gap","other~Xerror_code~2"~F_ms":~G,"retry_count":~G,"param_skeleton":~A,"list_only":{~b~dfalse},~L}}}]"##;

/// Pass-through MCP tool dispatch table encoded as compact newline-separated triples
/// (`canonical_tool_name\trpc_method\tmode`) to avoid 2.1 KiB of `__DATA_CONST` pointer relocations.
const MCP_SIMPLE_ROUTES_STR: &str = "\
flx_status\tstatus\t0\n\
flx_sub_list\tsub.list\t0\n\
flx_sub_add\tsub.fetch\t2\n\
flx_sub_refresh\tsub.refresh\t2\n\
flx_sub_remove\tsub.remove\t2\n\
flx_nodes_list\tnodes.list\t0\n\
flx_nodes_test\tnodes.test_latency\t1\n\
flx_heal\theal.run\t2\n\
flx_route_evolve_status\troute.evolve_status\t1\n\
flx_route_evolve_reset\troute.evolve_reset\t2\n\
flx_rules_list\trules.list\t0\n\
flx_rules_test\trules.test\t1\n\
flx_rules_draft\trules.draft\t2\n\
flx_rules_set\trules.set\t2\n\
flx_conn_quick_rule\tconn.quick_rule\t2\n\
flx_dns_geo_status\trules.geosite_status\t1\n\
flx_dns_explain_split\tdns.explain_split\t1\n\
flx_dns_stats\tdns.cache_stats\t0\n\
flx_diagnose\tdiagnose\t1\n\
flx_conn_timeline\tconn.timeline\t1\n\
flx_conn_diagnose\tconn.diagnose\t1\n\
flx_l1_observability\tl1.observability\t0\n\
flx_capture_waterfall\tcapture.waterfall\t1\n\
flx_capture_rewrite_list\tcapture.rewrite_list\t0\n\
flx_capture_rewrite_set\tcapture.rewrite_set\t2\n\
flx_capture_replay\tcapture.replay\t2\n\
flx_capture_export_har\tcapture.export_har\t1\n\
flx_isolated_proxy_create\tisolated_proxy.create\t2\n\
flx_mesh_status\tmesh.status\t0\n\
flx_mesh_peers\tmesh.peers\t0\n\
flx_mesh_pair_code\tpair.create\t1\n\
flx_mesh_path_probe\tmesh.path_probe\t1\n\
flx_mesh_expose\tmesh.expose\t2\n\
flx_circle_list\tcircle.list\t0\n\
flx_circle_exit_failover\tcircle.exit_failover\t2\n\
flx_intent_connect\tintent.connect\t2\n\
flx_liquid_status\tliquid.status\t0\n\
flx_sysproxy_set\tsysproxy.apply\t2\n\
flx_tun_set\ttun.set\t2\n\
flx_rollback\trollback\t2\n\
flx_audit_list\taudit.list\t1\n\
flx_audit_undo\tconfig.undo\t2\n\
flx_config_schema\tconfig.schema\t1\n\
flx_config_get\tconfig.get\t1\n\
flx_config_set\tconfig.set\t2\n\
flx_config_reset\tconfig.reset\t2\n\
flx_permissions_status\tpermissions.spec\t0\n\
flx_brain_status\tbrain.shared.status\t0\n\
flx_brain_set_primary\tbrain.route_model\t2\n\
flx_feedback_preview\tfeedback.preview\t2\n\
flx_feedback_crash_pending\tfeedback.crash_pending\t2\n\
flx_feedback_crash_dismiss\tfeedback.crash_dismiss\t2\n\
flx_feedback_friction\tfeedback.report_friction\t2";

pub(crate) fn lookup_mcp_simple_route(canonical: &str) -> Option<(&'static str, u8)> {
    for line in MCP_SIMPLE_ROUTES_STR.split('\n') {
        let mut parts = line.split('\t');
        if parts.next()? == canonical {
            let method = parts.next()?;
            let mode = parts
                .next()?
                .as_bytes()
                .first()
                .copied()?
                .wrapping_sub(b'0');
            return Some((method, mode));
        }
    }
    None
}
