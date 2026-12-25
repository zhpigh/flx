// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Mobile Open Access (MCP HTTP) 7-group capability catalog (57 mobile capabilities, 62 desktop total)
 * and resource access control definitions matching `flx-design.html` 1:1.
 */
public final class FlxOpenAccessCatalog {
    public static final class CapItem {
        public final String id;
        public final String titleZh;
        public final String titleEn;
        public final String descZh;
        public final String descEn;
        public final String level; // "read" | "write" | "high"
        public boolean enabled;

        public CapItem(String id, String tz, String te, String dz, String de, String level, boolean enabled) {
            this.id = id;
            this.titleZh = tz;
            this.titleEn = te;
            this.descZh = dz;
            this.descEn = de;
            this.level = level;
            this.enabled = enabled;
        }
    }

    public static final class CapGroup {
        public final String id;
        public final String nameZh;
        public final String nameEn;
        public final String descZh;
        public final String descEn;
        public final List<CapItem> items;

        public CapGroup(String id, String nz, String ne, String dz, String de, List<CapItem> items) {
            this.id = id;
            this.nameZh = nz;
            this.nameEn = ne;
            this.descZh = dz;
            this.descEn = de;
            this.items = items;
        }

        public int enabledCount() {
            int n = 0;
            for (CapItem it : items) if (it.enabled) n++;
            return n;
        }
    }

    public static final class ResourcePerm {
        public final String id;
        public final String nameZh;
        public final String nameEn;
        public final String kindZh;
        public final String kindEn;
        public String perm; // "inherit" | "deny_all" | "read_only" | "ask_approval" | "full_access"

        public ResourcePerm(String id, String nz, String ne, String kz, String ke, String perm) {
            this.id = id;
            this.nameZh = nz;
            this.nameEn = ne;
            this.kindZh = kz;
            this.kindEn = ke;
            this.perm = perm;
        }
    }

    public static final class OpenAccessState {
        public String activeTab = "connect"; // "connect" | "caps" | "perms"
        public String selectedEndpoint = "http:lan";
        public String selectedClient = "json";
        public String capLevelFilter = "all"; // "all" | "read" | "write" | "high"
        public String capSearch = "";
        public String globalPerm = "ask_approval";
        public boolean permMatrixOpen = false;
        public boolean autoRollback = true;
        public String permSearch = "";
        public boolean permOnlyCustom = false;
        public final List<CapGroup> groups = buildDefaultGroups();
        public final List<ResourcePerm> resources = buildDefaultResources();
    }

    private FlxOpenAccessCatalog() { }

    public static List<CapGroup> buildDefaultGroups() {
        List<CapGroup> out = new ArrayList<>();
        out.add(group("proxy", "\u4EE3\u7406\u3001\u8BA2\u9605\u4E0E\u8282\u70B9", "Proxy, Subscriptions & Nodes",
            "\u7BA1\u7406\u8BA2\u9605\u4E0E\u6D41\u91CF\u3001\u5168\u91CF\u771F\u5B9E\u6D4B\u901F\u3001\u5207\u6362\u6A21\u5F0F/\u51FA\u53E3\u4E0E\u6297\u5C01\u9501\u81EA\u6108",
            "Subscriptions, latency tests, mode/exit switching and self-healing",
            item("flx_status", "\u67E5\u770B\u72B6\u6001", "Status", "\u4EE3\u7406\u5F00\u5173\u3001\u5206\u6D41\u6A21\u5F0F\u3001\u51FA\u53E3\u4E0E\u79DF\u7EA6", "Proxy switch, mode, exit and active leases", "read", true),
            item("flx_sub_list", "\u8BA2\u9605\u5217\u8868", "List Subscriptions", "\u5168\u90E8\u8BA2\u9605\u7684\u5269\u4F59\u6D41\u91CF\u3001\u5230\u671F\u65F6\u95F4\u4E0E\u72B6\u6001", "All subscriptions, quota and expiry", "read", true),
            item("flx_sub_add", "\u5BFC\u5165\u8BA2\u9605", "Add Subscription", "\u652F\u6301 Clash / Shadowrocket / Base64 \u94FE\u63A5", "Import subscription URL or node URI", "write", true),
            item("flx_sub_refresh", "\u5237\u65B0\u8BA2\u9605", "Refresh Subscriptions", "\u65E0\u635F\u70ED\u5237\u65B0\u8BA2\u9605\u5E76\u66F4\u65B0\u8282\u70B9", "Hot-refresh subscriptions without dropping links", "write", true),
            item("flx_sub_remove", "\u5220\u9664\u8BA2\u9605", "Remove Subscription", "\u5220\u9664\u6307\u5B9A\u8BA2\u9605\u53CA\u5176\u4E0B\u5C5E\u8282\u70B9", "Delete a subscription and its nodes", "high", false),
            item("flx_nodes_list", "\u8282\u70B9\u5217\u8868", "List Nodes", "\u5168\u90E8\u53EF\u7528\u51FA\u53E3\u8282\u70B9\u3001\u5206\u7EC4\u4E0E\u5B9E\u6D4B\u5EF6\u8FDF", "Available exit nodes and measured RTT", "read", true),
            item("flx_nodes_test", "\u8282\u70B9\u6D4B\u901F", "Test Nodes", "\u5E76\u53D1\u5B9E\u6D4B\u8282\u70B9\u771F\u5B9E\u5EF6\u8FDF\uFF08\u96F6\u5047 0ms\uFF09", "Concurrent real TCP latency probe", "read", true),
            item("flx_nodes_select", "\u5207\u6362\u8282\u70B9", "Select Exit", "\u5207\u6362\u4E3B\u529B\u51FA\u53E3\u8282\u70B9\u6216\u7B56\u7565\u7EC4", "Switch active exit node or strategy", "write", true),
            item("flx_mode_set", "\u5207\u6362\u6A21\u5F0F", "Set Proxy Mode", "\u5207\u6362\u89C4\u5219 / \u5168\u5C40 / \u76F4\u8FDE\u6A21\u5F0F", "Switch rule, global or direct mode", "write", true),
            item("flx_diagnose_tcp", "TCP \u8FDE\u901A\u63A2\u6D4B", "TCP Probe", "\u5B9E\u6D4B\u6307\u5B9A\u4E3B\u673A\u7AEF\u53E3\u8FDE\u901A\u6027\u4E0E\u8017\u65F6", "Real TCP reachability and RTT probe", "read", true),
            item("flx_heal", "\u6297\u5C01\u9501\u81EA\u6108", "Self-Heal", "\u8FD0\u884C\u6297\u5C01\u9501\u81EA\u6108\u9636\u68AF\u5E76\u6062\u590D\u901A\u8DEF", "Run protocol ladder self-healing", "write", true),
            item("flx_route_evolve_status", "\u81EA\u8FDB\u5316\u8DEF\u7531\u72B6\u6001", "Route Evolve Status", "\u67E5\u770B\u5DF2\u6C89\u6DC0\u7684\u6700\u4F18\u51FA\u53E3\u504F\u597D", "Inspect learned optimal route preferences", "read", true),
            item("flx_route_evolve_reset", "\u91CD\u7F6E\u81EA\u8FDB\u5316\u8DEF\u7531", "Reset Route Evolve", "\u6E05\u7A7A\u81EA\u8FDB\u5316\u5B66\u4E60\u504F\u597D", "Reset learned route preferences", "write", true)
        ));
        out.add(group("rules", "\u5206\u6D41\u89C4\u5219\u4E0E\u9632\u6C61\u67D3 DNS", "Routing Rules & Split DNS",
            "\u67E5\u8BE2/\u8BD5\u8DD1/\u589E\u5220\u6539\u4E94\u7EF4\u5206\u6D41\u89C4\u5219\u3001\u4E34\u65F6\u89C4\u5219\u3001Geo \u5305\u4E0E\u5206\u6D41 DNS \u8BCA\u65AD",
            "5D rules, dry-run hit test, ephemeral overlays, Geo DB & split DNS",
            item("flx_rules_list", "\u89C4\u5219\u5217\u8868", "List Rules", "\u5168\u90E8\u5206\u6D41\u89C4\u5219\u4E0E\u5185\u7F6E\u670D\u52A1\u5305", "All routing rules and built-in sets", "read", true),
            item("flx_rules_test", "\u8BD5\u8DD1\u89C4\u5219", "Test Rule Hit", "\u6A21\u62DF\u57DF\u540D\u6216\u5E94\u7528\u7684\u89C4\u5219\u547D\u4E2D\u4E0E DNS \u51B3\u7B56", "Simulate rule & DNS evaluation", "read", true),
            item("flx_rules_draft", "\u81EA\u7136\u8BED\u8A00\u8349\u7A3F", "Natural Language Draft", "\u5C06\u81EA\u7136\u8BED\u8A00\u610F\u56FE\u8F6C\u4E3A\u89C4\u5219\u8349\u6848", "Preview rule draft from natural language", "read", true),
            item("flx_rules_set", "\u4FDD\u5B58\u89C4\u5219", "Save Rule", "\u65B0\u589E\u6216\u4FEE\u6539\u5206\u6D41\u89C4\u5219\u5E76\u70ED\u751F\u6548", "Create or update a routing rule", "write", true),
            item("flx_rules_delete", "\u5220\u9664\u89C4\u5219", "Delete Rule", "\u5220\u9664\u6307\u5B9A\u5206\u6D41\u89C4\u5219\u5E76\u70ED\u751F\u6548", "Remove a routing rule immediately", "write", true),
            item("flx_rules_temp_add", "\u4E34\u65F6\u8986\u76D6\u89C4\u5219", "Temp TTL Rule", "\u6DFB\u52A0\u5E26\u6709\u6548\u671F\u7684\u4E34\u65F6\u89C4\u5219", "Add expiring TTL overlay rule", "write", true),
            item("flx_conn_quick_rule", "\u8FDE\u63A5\u4E00\u952E\u8F6C\u89C4\u5219", "Quick Rule", "\u4ECE\u8BCA\u65AD\u7ED3\u679C\u76F4\u63A5\u751F\u6210\u70ED\u751F\u6548\u89C4\u5219", "Create rule directly from connection", "write", true),
            item("flx_dns_geo_status", "Geo \u89C4\u5219\u5305\u72B6\u6001", "Geo DB Status", "GeoIP/GeoSite \u7248\u672C\u4E0E\u6821\u9A8C\u548C", "GeoIP/GeoSite version & checksum", "read", true),
            item("flx_dns_explain_split", "\u5206\u6D41 DNS \u89E3\u91CA", "Explain Split DNS", "\u89E3\u6790\u8DEF\u5F84\u3001.flx \u9694\u79BB\u4E0E\u9632\u6295\u6BD2\u8BE6\u60C5", "Split DNS & .flx isolation trace", "read", true),
            item("flx_dns_stats", "DNS \u7F13\u5B58\u7EDF\u8BA1", "DNS Cache Stats", "\u7F13\u5B58\u547D\u4E2D\u4E0E\u6295\u6BD2\u62E6\u622A\u7EDF\u8BA1", "DNS cache hit & poisoning blocks", "read", true)
        ));
        out.add(group("diag", "\u5B9E\u65F6\u8BCA\u65AD\u4E0E\u6293\u5305", "Diagnostics & Capture",
            "URL/\u5B9E\u65F6\u6D41\u4E00\u952E\u8BCA\u65AD\u3001\u8FDE\u63A5\u65F6\u95F4\u8F74\u3001\u7011\u5E03\u56FE\u6293\u5305\u3001\u6539\u5199/Mock \u4E0E\u8131\u654F HAR",
            "Live diagnostics, connection timeline, waterfall capture & sanitized HAR",
            item("flx_diagnose", "\u7EFC\u5408\u94FE\u8DEF\u8BCA\u65AD", "Diagnose URL", "\u8BCA\u65AD\u6307\u5B9A URL \u7684\u8DEF\u7531\u51FA\u53E3\u4E0E TCP \u53EF\u8FBE\u6027", "Diagnose route exit and TCP reachability", "read", true),
            item("flx_conn_timeline", "\u8FDE\u63A5\u65F6\u95F4\u8F74", "Connection Timeline", "\u6309\u5E94\u7528\u6216\u57DF\u540D\u67E5\u8BE2\u5B9E\u65F6\u8FDE\u63A5\u7EDF\u8BA1", "Query live connections by app or domain", "read", true),
            item("flx_conn_diagnose", "\u8FDE\u63A5\u5F02\u5E38\u8BCA\u65AD", "Diagnose Failure", "\u6392\u67E5\u6162\u901F/\u62E6\u622A/\u8D85\u65F6\u539F\u56E0\u5E76\u7ED9\u51FA\u5EFA\u8BAE", "Diagnose slow, blocked or timed-out flows", "read", true),
            item("flx_l1_observability", "L1 \u53EF\u89C2\u6D4B\u603B\u89C8", "L1 Observability", "\u6C47\u603B\u6D3B\u8DC3\u96A7\u9053\u3001DNS \u4E0E\u6545\u969C\u8F6C\u79FB", "Summary of active tunnels, DNS & failover", "read", true),
            item("flx_capture_waterfall", "\u6293\u5305\u7011\u5E03\u56FE", "Capture Waterfall", "HTTP/HTTPS \u5404\u9636\u6BB5\u771F\u5B9E\u8017\u65F6\u4E0E\u9690\u79C1\u7ED5\u8FC7", "Real HTTP timings with privacy bypass", "read", true),
            item("flx_capture_rewrite_list", "\u6539\u5199\u89C4\u5219\u5217\u8868", "Rewrite Rules", "\u5F53\u524D\u751F\u6548\u7684\u8BF7\u6C42\u6539\u5199 / Mock \u89C4\u5219", "Active HTTP rewrite and mock rules", "read", true),
            item("flx_capture_rewrite_set", "\u8BBE\u7F6E\u6539\u5199\u89C4\u5219", "Set Rewrite Rule", "\u65B0\u589E\u6216\u542F\u505C HTTP \u6539\u5199\u4E0E Mock", "Add or toggle rewrite rules", "write", true),
            item("flx_capture_replay", "\u6293\u5305\u8BF7\u6C42\u91CD\u653E", "Replay Capture", "\u5728 SSRF \u9632\u62A4\u4E0B\u91CD\u653E\u6307\u5B9A\u6293\u5305", "Replay captured request with SSRF guard", "write", true),
            item("flx_capture_export_har", "\u5BFC\u51FA\u8131\u654F HAR", "Export HAR", "\u81EA\u52A8\u8131\u654F\u5BC6\u94A5/Cookie/Token \u4E3A [REDACTED]", "Export sanitized HAR 1.2 archive", "read", true)
        ));
        out.add(group("mesh", "\u8BBE\u5907\u7EC4\u7F51", "Device Mesh",
            "\u8BBE\u5907\u914D\u5BF9\u3001\u865A\u62DF\u5C40\u57DF\u7F51\u7BA1\u7406\u3001P2P \u6253\u6D1E\u63A2\u6D4B\u3001\u51FA\u53E3\u501F\u9053\u4E0E\u591A\u8DEF\u5F84\u62E9\u4F18",
            "Device pairing, virtual LANs, P2P hole punching & multi-path routing",
            item("flx_mesh_status", "\u7EC4\u7F51\u72B6\u6001", "Mesh Status", "\u865A\u62DF\u5C40\u57DF\u7F51\u72B6\u6001\u3001\u672C\u673A IP \u4E0E\u8DEF\u7531\u8868", "Virtual LAN state, local IP & routes", "read", true),
            item("flx_mesh_peers", "\u8BBE\u5907\u5217\u8868", "List Peers", "\u5168\u90E8\u5DF2\u914D\u5BF9\u8BBE\u5907\u3001\u5728\u7EBF\u72B6\u6001\u4E0E\u8DEF\u5F84", "Paired devices, status & P2P/relay path", "read", true),
            item("flx_mesh_pair_code", "\u751F\u6210\u914D\u5BF9\u7801", "Generate Pair Code", "\u751F\u6210\u4E00\u6B21\u6027\u914D\u5BF9\u7801\u4F9B\u5176\u4ED6\u8BBE\u5907\u52A0\u5165", "Generate one-time pairing code", "write", true),
            item("flx_mesh_path_probe", "\u8DEF\u5F84\u63A2\u6D4B\u4E0E\u6253\u6D1E", "Probe P2P Path", "\u4E3B\u52A8\u89E6\u53D1 UDP \u6253\u6D1E\u4EE5\u5347\u683C P2P \u76F4\u8FDE", "Trigger UDP hole-punching probe", "read", true),
            item("flx_circle_list", "\u865A\u62DF\u5C40\u57DF\u7F51\u5217\u8868", "List LANs", "\u5168\u90E8\u865A\u62DF\u5C40\u57DF\u7F51\u3001\u7F51\u6BB5\u4E0E\u5171\u4EAB\u51FA\u53E3", "All virtual LANs and subnets", "read", true),
            item("flx_circle_exit_failover", "\u5207\u6362\u5171\u4EAB\u51FA\u53E3", "Switch LAN Exit", "\u5207\u6362\u6216\u6545\u969C\u8F6C\u79FB\u5C40\u57DF\u7F51\u501F\u9053\u51FA\u53E3", "Failover shared exit device", "high", false),
            item("flx_intent_connect", "\u6309\u610F\u56FE\u5EFA\u94FE", "Intent Connect", "\u6309\u76EE\u6807\u610F\u56FE\u81EA\u52A8\u5339\u914D\u6700\u4F18\u52A0\u5BC6\u901A\u8DEF", "Match optimal tunnel lease by intent", "write", true),
            item("flx_liquid_status", "\u6DB2\u6001\u7EC4\u7F51\u72B6\u6001", "Liquid Mesh Status", "\u591A\u8DEF\u5F84\u8D28\u91CF\u4E0E\u8BBE\u5907\u534F\u540C\u5B9E\u65F6\u72B6\u6001", "Multi-path quality & mesh status", "read", true),
            item("flx_liquid_route", "\u6DB2\u6001\u8DEF\u5F84\u6C42\u89E3", "Solve Route", "\u6309\u5EF6\u8FDF\u4E0E\u5E26\u5BBD QoS \u6C42\u89E3\u6700\u4F18\u8DEF\u5F84", "Solve optimal QoS transport path", "read", true)
        ));
        out.add(group("sys", "VPN \u63A5\u7BA1\u4E0E\u5BA1\u8BA1\u56DE\u6EDA", "VPN Tunnel & Audit Rollback",
            "\u7CFB\u7EDF VPN \u96A7\u9053\u63A5\u7BA1\u3001\u4E00\u952E\u56DE\u6EDA\u4E0E\u5BA1\u8BA1\u64A4\u9500",
            "System VPN takeover, anti-lockout rollback and audit undo",
            item("flx_tun_set", "VPN \u96A7\u9053\u63A5\u7BA1", "VPN Tunnel Control", "\u542F\u505C\u7CFB\u7EDF VPN \u5168\u6D41\u91CF\u63A5\u7BA1\uFF08\u652F\u6301\u540E\u53F0\u4FDD\u6D3B\uFF09", "Start/stop system VPN takeover", "high", false),
            item("flx_rollback", "\u5B89\u5168\u5FEB\u7167\u56DE\u6EDA", "Safe Rollback", "\u7ACB\u5373\u56DE\u6EDA\u5230\u4E0A\u4E00\u4E2A\u5B89\u5168\u8DEF\u7531\u5FEB\u7167", "Restore last safe routing snapshot", "high", true),
            item("flx_audit_list", "\u64CD\u4F5C\u65E5\u5FD7\u67E5\u8BE2", "Audit Logs", "\u67E5\u8BE2\u8131\u654F\u64CD\u4F5C\u65E5\u5FD7\uFF08\u6309\u4EBA/AI/\u5F02\u5E38\u7B5B\u9009\uFF09", "Query sanitized activity logs", "read", true),
            item("flx_audit_undo", "\u64A4\u9500\u5355\u6761\u53D8\u66F4", "Undo Change", "\u64A4\u9500\u6307\u5B9A\u53EF\u9006\u914D\u7F6E\u53D8\u66F4", "Undo a reversible state mutation", "write", true)
        ));
        out.add(group("settings", "\u5E94\u7528\u8BBE\u7F6E\u4E0E\u504F\u597D", "App Settings & Preferences",
            "\u67E5\u8BE2/\u4FEE\u6539\u901A\u7528\u4E0E\u9AD8\u7EA7\u504F\u597D\u3001\u67E5\u7CFB\u7EDF\u6743\u9650\uFF08\u4E25\u7981 AI \u81EA\u6539\u6743\u9650\u4E0A\u9650\uFF09",
            "Read/update preferences and check system permissions",
            item("flx_config_schema", "\u914D\u7F6E\u9879\u7ED3\u6784", "Config Schema", "\u83B7\u53D6\u5168\u90E8\u53EF\u914D\u7F6E\u9879\u7684\u540D\u79F0\u4E0E\u9ED8\u8BA4\u503C", "Inspect configurable preference schema", "read", true),
            item("flx_config_get", "\u8BFB\u53D6\u914D\u7F6E\u9879", "Get Config", "\u8BFB\u53D6\u8BBE\u7F6E\u9879\uFF08\u5BC6\u94A5\u81EA\u52A8\u8131\u654F\uFF09", "Read settings with automatic redaction", "read", true),
            item("flx_config_set", "\u4FEE\u6539\u914D\u7F6E\u9879", "Set Config", "\u4FEE\u6539\u901A\u7528\u4E0E\u9AD8\u7EA7\u504F\u597D\u5E76\u8BB0\u5165\u65E5\u5FD7", "Update preferences with audit record", "write", true),
            item("flx_config_reset", "\u6062\u590D\u9ED8\u8BA4\u8BBE\u7F6E", "Reset Config", "\u91CD\u7F6E\u5E94\u7528\u504F\u597D\uFF08\u4FDD\u7559\u8BA2\u9605\u4E0E\u8BBE\u5907\uFF09", "Reset preferences while keeping nodes", "high", false),
            item("flx_permissions_status", "\u7CFB\u7EDF\u6743\u9650\u72B6\u6001", "Permissions Status", "\u5B9E\u65F6\u68C0\u6D4B 5 \u9879\u7CFB\u7EDF\u6743\u9650\u6388\u6743\u72B6\u6001", "Inspect all 5 mobile permission states", "read", true),
            item("flx_brain_status", "AI \u5927\u8111\u72B6\u6001", "AI Status", "\u5F53\u524D\u4E3B\u529B\u6A21\u578B\u4E0E\u6D4B\u901F\uFF08\u4E0D\u66B4\u9732\u660E\u6587 Key\uFF09", "Inspect active AI engine status", "read", true),
            item("flx_brain_set_primary", "\u5207\u6362\u4E3B\u529B\u6A21\u578B", "Set Primary AI", "\u5207\u6362\u9ED8\u8BA4 AI \u6A21\u578B\u504F\u597D", "Switch preferred AI engine", "write", true)
        ));
        out.add(group("feedback", "\u53CD\u9988\u4E0E\u4F53\u9A8C\u8BCA\u65AD", "Feedback & Diagnostics",
            "\u751F\u6210/\u63D0\u4EA4\u8131\u654F\u53CD\u9988\u5305\u3001\u5904\u7406\u5D29\u6E83\u63D0\u9192\u4E0E\u8BB0\u5F55\u4F53\u9A8C\u6469\u64E6\u4FE1\u53F7",
            "Sanitized feedback bundles, crash prompts and friction signals",
            item("flx_feedback_preview", "\u8131\u654F\u53CD\u9988\u9884\u89C8", "Feedback Preview", "\u751F\u6210\u8131\u654F\u8BCA\u65AD\u9884\u89C8", "Build redacted diagnostics preview", "read", true),
            item("flx_feedback_submit", "\u63D0\u4EA4\u53CD\u9988\u5305", "Submit Feedback", "\u63D0\u4EA4\u6216\u5BFC\u51FA\u8131\u654F\u53CD\u9988\u5305", "Submit sanitized feedback bundle", "write", true),
            item("flx_feedback_crash_pending", "\u68C0\u67E5\u5D29\u6E83\u63D0\u9192", "Pending Crashes", "\u68C0\u67E5\u672A\u5904\u7406\u7684\u5F02\u5E38\u5D29\u6E83\u62A5\u544A", "Check pending crash reports", "read", true),
            item("flx_feedback_crash_dismiss", "\u5FFD\u7565\u5D29\u6E83\u63D0\u9192", "Dismiss Crash", "\u5173\u95ED\u5DF2\u67E5\u770B\u7684\u5D29\u6E83\u63D0\u793A", "Dismiss reviewed crash prompt", "write", true),
            item("flx_feedback_friction", "\u4F53\u9A8C\u6469\u64E6\u8BB0\u5F55", "Friction Signal", "\u8BB0\u5F55\u4F7F\u7528\u6469\u64E6\u4FE1\u53F7", "Record UX friction telemetry locally", "write", true)
        ));
        return out;
    }

    public static List<ResourcePerm> buildDefaultResources() {
        List<ResourcePerm> out = new ArrayList<>();
        out.add(new ResourcePerm("r1", "\u9ED8\u8BA4\u8BA2\u9605", "Default Subscription", "\u8BA2\u9605", "Subscription", "inherit"));
        out.add(new ResourcePerm("r3", "\u9ED8\u8BA4\u5C40\u57DF\u7F51", "Default LAN", "\u865A\u62DF\u5C40\u57DF\u7F51 \u00B7 100.64.1.0/24", "Virtual LAN \u00B7 100.64.1.0/24", "inherit"));
        out.add(new ResourcePerm("r5", "VPN \u901A\u9053\u4E0E\u7F51\u7EDC\u6269\u5C55", "VPN Tunnel & Extension", "\u7CFB\u7EDF\u7F51\u7EDC\u6269\u5C55", "System Network Extension", "read_only"));
        return out;
    }

    private static CapGroup group(String id, String nz, String ne, String dz, String de, CapItem... items) {
        List<CapItem> list = new ArrayList<>(items.length);
        Collections.addAll(list, items);
        return new CapGroup(id, nz, ne, dz, de, list);
    }

    private static CapItem item(String id, String tz, String te, String dz, String de, String lv, boolean on) {
        return new CapItem(id, tz, te, dz, de, lv, on);
    }
}
