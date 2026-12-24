//! Extended MCP tool definitions (Groups 4–7: mesh, sys, settings, feedback = 29 tools)
//! combined with `mcp_schema.rs` (Groups 1–3: proxy, rules, diag = 33 tools) for all 62 V1 capabilities.

/// Compact schema JSON array for Groups 4–7 (29 tools).
pub(crate) const MCP_TOOLS_COMPACT_EXT: &str = concat!(
    // Group 4: mesh (10)
    r#"[~Nmesh_status"~DInspect virtual LAN mesh status, local virtual IP, and encrypted routes.",~I~O~L}}},~Nmesh_peers"~DList paired mesh devices, online status, and direct/relay paths.",~I~O~L}}},~Nmesh_pair_code"~DGenerate one-time pairing code/URI for adding a device to the mesh.",~I~O"relay":~S,"ttl_secs":{~i~m30,~M3600,~d300},~L}}},~Nmesh_path_probe"~DProbe UDP hole-punching and direct vs relay path quality for a mesh peer.",~I~R"peer_id"~P"peer_id":~S,~C,"direct_addr":~S,"relay_addr":~S,"probe_rounds":{~i~m1,~M10,~d3},~L}}},~Nmesh_expose"~DExpose local port on virtual LAN mesh under strict ACL protection.",~I~R"port"~P"port":{~i~m1,~M65535},"allowed_peers":~A,"label":~S,~E}}},~Ncircle_list"~DList virtual LAN circles, subnets, and shared exit devices.",~I~O~L}}},~Ncircle_exit_failover"~DSwitch or failover shared exit node for a virtual LAN circle.",~I~R"circle_id"~P~C,"requester_peer_id":~S,"action":{~s"status","resolve","register","revoke","set_health"]},"peer_id":~S,"mode":~S,"priority":~G,"healthy":~B,"rtt_ms":~G,~L}}},~Nintent_connect"~DRequest intent-based isolated proxy or encrypted path lease.",~I~R"target"~P"target":~S,"capability":~S,"preferred_region":~S,"max_latency_ms":~G,"ttl_secs":{~i~d120},"preferred_medium":{~s"ip_internet","quic_datagram","https_relay","local_near_field_mesh","delay_tolerant_dtn"]},"preferred_kex":{~s"x25519","hybrid_x25519_ml_kem_768"]},~E}}},~Nliquid_status"~DInspect Liquid Mesh multipath quality and cooperative exit status.",~I~O~L}}},~Nliquid_route"~DSolve QoS-aware Liquid Mesh optimal transport path.",~I~R"target"~P"target":~S,"qos_class":{~s"signaling","realtime_av","spatial_sensor","control_tunnel","database_long_lived","object_stream","bulk","Signaling","RealtimeAv","SpatialSensor","ControlTunnel","DatabaseLongLived","ObjectStream","Bulk"]},~L}}}"#,
    // Group 5: sys (6)
    r#",~Nscript_run"~DRun or dry-run a sandboxed orchestration script with rollback protection.",~I~R"code"~P"lang":{~s"js","py","sh"],~d"js"},"code":~S,"dry_run":{~b~dtrue},~E,~L}}},~Nsysproxy_set"~DEnable or disable OS system proxy takeover with 10s anti-lockout rollback.",~I~R"enabled"~P"enabled":~B,~E,~L}}},~Ntun_set"~DEnable or disable transparent virtual NIC (TUN) takeover with self-heal.",~I~R"enabled"~P"enabled":~B,~E,~L}}},~Nrollback"~DRoll back immediately to the previous safe routing snapshot.",~I~O"snapshot_id":~S,~E}}},~Naudit_list"~DQuery sanitized audit log entries (filterable by actor/risk/keyword).",~I~O"actor_kind":{~s"human","ai","system"]},"limit":{~i~m1,~M500,~d50},"keyword":~S,~L}}},~Naudit_undo"~DUndo a reversible configuration mutation by transaction ID.",~I~R"tx_id"~P"tx_id":~S,~E,~L}}}"#,
    // Group 6: settings (8 — V2-ready brain hooks clearly marked)
    r#",~Nhelp"~DList flx CLI subcommands, MCP capability catalog, and usage reference.",~I~O"topic":~S,~L}}},~Nconfig_schema"~DRead all configurable preference keys, types, ranges, and defaults.",~I~O"query":~S,"kind":~S,"limit":{~i~m1,~M256,~d100},~L}}},~Nconfig_get"~DRead all or a specific configuration value (secrets automatically redacted).",~I~O"key":~S,~L}}},~Nconfig_set"~DModify general/advanced preference (audited, undoable; AI cannot elevate permission ceiling).",~I~R"key","value"~P"key":~S,"value":{},"confirm":~B,~E,~L}}},~Nconfig_reset"~DReset application preferences to defaults while preserving subscriptions, nodes, and mesh peers.",~I~O"key":~S,"confirm":~B,~E,~L}}},~Npermissions_status"~DInspect real-time OS system permission grant status.",~I~O~L}}},~Nbrain_status"~D[v2-ready] Inspect AI brain primary model, slots, and status (never exposes plaintext keys).",~I~O~L}}},~Nbrain_set_primary"~D[v2-ready] Switch primary AI brain engine or per-scene model preference.",~I~R"engine_id"~P"engine_id":~S,"model":~S,"scene":~S,~E,~L}}}"#,
    // Group 7: feedback (5)
    r#",~Nfeedback_preview"~DBuild sanitized diagnostics feedback preview (strips secrets and traffic payloads).",~I~R"summary"~P"summary":~S,"kind":{~s"bug","feature","friction","crash"],~d"bug"},"repro_steps":~A,"error_code":~S,"latency_ms":~G,"include_env":{~b~dtrue},"contact_optional":~S,~L}}},~Nfeedback_submit"~DSubmit or export sanitized feedback bundle with explicit user consent.",~I~R"user_consented"~P"user_consented":~B,"channel":{~s"dry-run","local-bundle","mailto","github-url","anonymous-relay"],~d"dry-run"},"summary":~S,"kind":{~s"bug","feature","friction","crash"]},"from_pending_crash":{~b~dfalse},"bundle_dir":~S,"relay_url":~S,"repro_steps":~A,"error_code":~S,~L}}},~Nfeedback_crash_pending"~DCheck pending crash report notice.",~I~O~L}}},~Nfeedback_crash_dismiss"~DDismiss pending crash report notice.",~I~O~L}}},~Nfeedback_friction"~DRecord or query UX friction signals for continuous improvement.",~I~O"tool_or_cmd":~S,"summary":~S,"category":{~s"route_failure","timeout","retry_burst","unexpected_error","human_preempted","capability_gap","other"]},"error_code":~S,"latency_ms":~G,"retry_count":~G,"param_skeleton":~A,"list_only":{~b~dfalse},~L}}}]"#,
);

/// Pass-through MCP tool dispatch table for all direct-mapped canonical tools:
/// `(canonical_tool_name, rpc_method, mode)` where:
/// mode `0` = empty `{}`, `1` = raw `args`, `2` = `with_ai_actor(args)`.
pub(crate) const MCP_SIMPLE_ROUTES: &[(&str, &str, u8)] = &[
    // Group 1: proxy
    ("flx_status", "status", 0),
    ("flx_sub_list", "sub.list", 0),
    ("flx_sub_add", "sub.fetch", 2),
    ("flx_sub_refresh", "sub.refresh", 2),
    ("flx_sub_remove", "sub.remove", 2),
    ("flx_nodes_list", "nodes.list", 0),
    ("flx_nodes_test", "nodes.test_latency", 1),
    ("flx_heal", "heal.run", 2),
    ("flx_route_evolve_status", "route.evolve_status", 1),
    ("flx_route_evolve_reset", "route.evolve_reset", 2),
    // Group 2: rules
    ("flx_rules_list", "rules.list", 0),
    ("flx_rules_test", "rules.test", 1),
    ("flx_rules_draft", "rules.draft", 2),
    ("flx_rules_set", "rules.set", 2),
    ("flx_conn_quick_rule", "conn.quick_rule", 2),
    ("flx_dns_geo_status", "rules.geosite_status", 1),
    ("flx_dns_explain_split", "dns.explain_split", 1),
    ("flx_dns_stats", "dns.cache_stats", 0),
    // Group 3: diag
    ("flx_diagnose", "diagnose", 1),
    ("flx_conn_timeline", "conn.timeline", 1),
    ("flx_conn_diagnose", "conn.diagnose", 1),
    ("flx_l1_observability", "l1.observability", 0),
    ("flx_capture_waterfall", "capture.waterfall", 1),
    ("flx_capture_rewrite_list", "capture.rewrite_list", 0),
    ("flx_capture_rewrite_set", "capture.rewrite_set", 2),
    ("flx_capture_replay", "capture.replay", 2),
    ("flx_capture_export_har", "capture.export_har", 1),
    ("flx_isolated_proxy_create", "isolated_proxy.create", 2),
    // Group 4: mesh
    ("flx_mesh_status", "mesh.status", 0),
    ("flx_mesh_peers", "mesh.peers", 0),
    ("flx_mesh_pair_code", "pair.create", 1),
    ("flx_mesh_path_probe", "mesh.path_probe", 1),
    ("flx_mesh_expose", "mesh.expose", 2),
    ("flx_circle_list", "circle.list", 0),
    ("flx_circle_exit_failover", "circle.exit_failover", 2),
    ("flx_intent_connect", "intent.connect", 2),
    ("flx_liquid_status", "liquid.status", 0),
    // Group 5: sys
    ("flx_sysproxy_set", "sysproxy.apply", 2),
    ("flx_tun_set", "tun.set", 2),
    ("flx_rollback", "rollback", 2),
    ("flx_audit_list", "audit.list", 1),
    ("flx_audit_undo", "config.undo", 2),
    // Group 6: settings
    ("flx_config_schema", "config.schema", 1),
    ("flx_config_get", "config.get", 1),
    ("flx_config_set", "config.set", 2),
    ("flx_config_reset", "config.reset", 2),
    ("flx_permissions_status", "permissions.spec", 0),
    ("flx_brain_status", "brain.shared.status", 0),
    ("flx_brain_set_primary", "brain.route_model", 2),
    // Group 7: feedback
    ("flx_feedback_preview", "feedback.preview", 2),
    ("flx_feedback_crash_pending", "feedback.crash_pending", 2),
    ("flx_feedback_crash_dismiss", "feedback.crash_dismiss", 2),
    ("flx_feedback_friction", "feedback.report_friction", 2),
];
