//! Static 62-capability Open Access MCP metadata catalog matching `flx-design.html` L2363–2465.

/// Risk classification aligned with `flx-design.html` Open Access (`read` / `write` / `danger`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskLevel {
    Read,
    Write,
    Danger,
}

impl RiskLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Danger => "danger",
        }
    }
}

/// Authoritative static metadata for each of the 62 V1 MCP capabilities.
#[derive(Debug, Clone, Copy)]
pub struct ToolMeta {
    pub id: &'static str,
    pub group: &'static str,
    pub risk: RiskLevel,
    pub default_enabled: bool,
    pub v2_ready: bool,
}

const fn meta(
    id: &'static str,
    group: &'static str,
    risk: RiskLevel,
    default_enabled: bool,
    v2_ready: bool,
) -> ToolMeta {
    ToolMeta {
        id,
        group,
        risk,
        default_enabled,
        v2_ready,
    }
}

/// Exact 62 capabilities: proxy(13) + rules(10) + diag(10) + mesh(10) + sys(6) + settings(8) + feedback(5).
pub const TOOL_CATALOG_META: &[ToolMeta] = &[
    // Group 1: proxy (13)
    meta("flx_status", "proxy", RiskLevel::Read, true, false),
    meta("flx_sub_list", "proxy", RiskLevel::Read, true, false),
    meta("flx_sub_add", "proxy", RiskLevel::Write, true, false),
    meta("flx_sub_refresh", "proxy", RiskLevel::Write, true, false),
    meta("flx_sub_remove", "proxy", RiskLevel::Danger, false, false),
    meta("flx_nodes_list", "proxy", RiskLevel::Read, true, false),
    meta("flx_nodes_test", "proxy", RiskLevel::Read, true, false),
    meta("flx_nodes_select", "proxy", RiskLevel::Write, true, false),
    meta("flx_mode_set", "proxy", RiskLevel::Write, true, false),
    meta("flx_diagnose_tcp", "proxy", RiskLevel::Read, true, false),
    meta("flx_heal", "proxy", RiskLevel::Write, true, false),
    meta(
        "flx_route_evolve_status",
        "proxy",
        RiskLevel::Read,
        true,
        false,
    ),
    meta(
        "flx_route_evolve_reset",
        "proxy",
        RiskLevel::Write,
        true,
        false,
    ),
    // Group 2: rules (10)
    meta("flx_rules_list", "rules", RiskLevel::Read, true, false),
    meta("flx_rules_test", "rules", RiskLevel::Read, true, false),
    meta("flx_rules_draft", "rules", RiskLevel::Read, true, false),
    meta("flx_rules_set", "rules", RiskLevel::Write, true, false),
    meta("flx_rules_delete", "rules", RiskLevel::Write, true, false),
    meta("flx_rules_temp_add", "rules", RiskLevel::Write, true, false),
    meta(
        "flx_conn_quick_rule",
        "rules",
        RiskLevel::Write,
        true,
        false,
    ),
    meta("flx_dns_geo_status", "rules", RiskLevel::Read, true, false),
    meta(
        "flx_dns_explain_split",
        "rules",
        RiskLevel::Read,
        true,
        false,
    ),
    meta("flx_dns_stats", "rules", RiskLevel::Read, true, false),
    // Group 3: diag (10)
    meta("flx_diagnose", "diag", RiskLevel::Read, true, false),
    meta("flx_conn_timeline", "diag", RiskLevel::Read, true, false),
    meta("flx_conn_diagnose", "diag", RiskLevel::Read, true, false),
    meta("flx_l1_observability", "diag", RiskLevel::Read, true, false),
    meta(
        "flx_capture_waterfall",
        "diag",
        RiskLevel::Read,
        true,
        false,
    ),
    meta(
        "flx_capture_rewrite_list",
        "diag",
        RiskLevel::Read,
        true,
        false,
    ),
    meta(
        "flx_capture_rewrite_set",
        "diag",
        RiskLevel::Write,
        true,
        false,
    ),
    meta("flx_capture_replay", "diag", RiskLevel::Write, true, false),
    meta(
        "flx_capture_export_har",
        "diag",
        RiskLevel::Read,
        true,
        false,
    ),
    meta(
        "flx_isolated_proxy_create",
        "diag",
        RiskLevel::Write,
        true,
        false,
    ),
    // Group 4: mesh (10)
    meta("flx_mesh_status", "mesh", RiskLevel::Read, true, false),
    meta("flx_mesh_peers", "mesh", RiskLevel::Read, true, false),
    meta("flx_mesh_pair_code", "mesh", RiskLevel::Write, true, false),
    meta("flx_mesh_path_probe", "mesh", RiskLevel::Read, true, false),
    meta("flx_mesh_expose", "mesh", RiskLevel::Danger, false, false),
    meta("flx_circle_list", "mesh", RiskLevel::Read, true, false),
    meta(
        "flx_circle_exit_failover",
        "mesh",
        RiskLevel::Danger,
        false,
        false,
    ),
    meta("flx_intent_connect", "mesh", RiskLevel::Write, true, false),
    meta("flx_liquid_status", "mesh", RiskLevel::Read, true, false),
    meta("flx_liquid_route", "mesh", RiskLevel::Read, true, false),
    // Group 5: sys (6)
    meta("flx_script_run", "sys", RiskLevel::Danger, true, false),
    meta("flx_sysproxy_set", "sys", RiskLevel::Danger, false, false),
    meta("flx_tun_set", "sys", RiskLevel::Danger, false, false),
    meta("flx_rollback", "sys", RiskLevel::Danger, true, false),
    meta("flx_audit_list", "sys", RiskLevel::Read, true, false),
    meta("flx_audit_undo", "sys", RiskLevel::Write, true, false),
    // Group 6: settings (8) — V2-ready brain hooks cleanly flagged
    meta("flx_help", "settings", RiskLevel::Read, true, false),
    meta(
        "flx_config_schema",
        "settings",
        RiskLevel::Read,
        true,
        false,
    ),
    meta("flx_config_get", "settings", RiskLevel::Read, true, false),
    meta("flx_config_set", "settings", RiskLevel::Write, true, false),
    meta(
        "flx_config_reset",
        "settings",
        RiskLevel::Danger,
        false,
        false,
    ),
    meta(
        "flx_permissions_status",
        "settings",
        RiskLevel::Read,
        true,
        false,
    ),
    meta("flx_brain_status", "settings", RiskLevel::Read, true, true),
    meta(
        "flx_brain_set_primary",
        "settings",
        RiskLevel::Write,
        true,
        true,
    ),
    // Group 7: feedback (5)
    meta(
        "flx_feedback_preview",
        "feedback",
        RiskLevel::Read,
        true,
        false,
    ),
    meta(
        "flx_feedback_submit",
        "feedback",
        RiskLevel::Write,
        true,
        false,
    ),
    meta(
        "flx_feedback_crash_pending",
        "feedback",
        RiskLevel::Read,
        true,
        false,
    ),
    meta(
        "flx_feedback_crash_dismiss",
        "feedback",
        RiskLevel::Write,
        true,
        false,
    ),
    meta(
        "flx_feedback_friction",
        "feedback",
        RiskLevel::Write,
        true,
        false,
    ),
];

/// Map legacy Wave 1–90A MCP tool aliases to their canonical V1 62-capability IDs.
pub fn canonical_tool_id(name: &str) -> &str {
    match name {
        "flx_list_nodes" => "flx_nodes_list",
        "flx_probe_target" => "flx_diagnose_tcp",
        "flx_switch_mode" => "flx_mode_set",
        "flx_select_node" => "flx_nodes_select",
        "flx_add_temp_rule" => "flx_rules_temp_add",
        "flx_create_isolated_proxy" => "flx_isolated_proxy_create",
        "flx_geo_status" => "flx_dns_geo_status",
        "flx_dns_cache_stats" => "flx_dns_stats",
        "flx_feedback_report_friction" => "flx_feedback_friction",
        other => other,
    }
}

pub fn lookup_tool_meta(name: &str) -> Option<&'static ToolMeta> {
    let canonical = canonical_tool_id(name);
    TOOL_CATALOG_META.iter().find(|m| m.id == canonical)
}
