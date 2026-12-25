// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;

/**
 * V1 release scope, 3-line Home summary cells, Rule DB + Remote Rule-Sets,
 * Subscription fetch_via/user_agent, Mesh Stealth/Exit/Subnet, Open Access HTTP-only
 * per-LAN whitelist, Zero-Tab Feedback, Android permissions & V1 JSON-RPC request builders.
 */
public final class FlxV1Models {
    public static final boolean SHOW_BUILTIN_AI = false;
    public static final boolean SHOW_LIVE_CONNS = false;
    public static final boolean SHOW_V2_DEVICES = false;
    public static final boolean SHOW_TRAFFIC_TAKEOVER_TOGGLE = false;
    public static final boolean OPEN_ACCESS_HTTP_ONLY = true;
    public static final String BACKUP_EXTENSION = "flxbackup";
    public static final String BACKUP_MIME_TYPE = "application/octet-stream";

    public static final String[] DESKTOP_PRIMARY_NAV = {"home", "proxy", "mesh"};
    public static final String[] DESKTOP_FOOTER_NAV = {"feedback", "settings"};
    public static final String[] MOBILE_BOTTOM_TABS = {"home", "proxy", "mesh", "feedback", "settings"};
    public static final String[] SETTINGS_TABS_V1 = {
        "general", "open_access", "permissions", "logs", "advanced", "about"
    };
    public static final String[] SUB_FETCH_VIA = {"auto", "direct", "proxy"};
    public static final String[] SUB_USER_AGENTS = {"flx", "clash", "shadowrocket"};

    public static final class HomeSummaryCell {
        public final String id;
        public final String line1Label;
        public final String line2Value;
        public final String line3Detail;

        public HomeSummaryCell(String id, String line1Label, String line2Value, String line3Detail) {
            this.id = id;
            this.line1Label = line1Label;
            this.line2Value = line2Value;
            this.line3Detail = line3Detail;
        }
    }

    public static final class PermissionItem {
        public final String id;
        public final String title;
        public final String technicalKey;
        public final String detail;

        public PermissionItem(String id, String title, String technicalKey, String detail) {
            this.id = id;
            this.title = title;
            this.technicalKey = technicalKey;
            this.detail = detail;
        }
    }

    public static final List<PermissionItem> ANDROID_PERMISSIONS = Collections.unmodifiableList(Arrays.asList(
        new PermissionItem(
            "vpn_service",
            "Android VpnService Tunnel",
            "android.net.VpnService (FlxVpnService)",
            "System-wide TUN packet takeover with per-app bypass and Fake-IP DNS."
        ),
        new PermissionItem(
            "battery_opt",
            "Battery Optimization Exemption",
            "Settings -> Unrestricted Background Battery",
            "Prevent Doze mode from suspending mesh keepalives and local HTTP MCP."
        ),
        new PermissionItem(
            "foreground_notify",
            "Foreground Tunnel Notification",
            "POST_NOTIFICATIONS + FOREGROUND_SERVICE_SPECIAL_USE",
            "Persistent connection indicator and first-time peer approval alerts."
        ),
        new PermissionItem(
            "local_lan",
            "Local Wi-Fi Mesh Discovery",
            "Private LAN Socket",
            "Direct P2P peer discovery and per-circle HTTP MCP whitelist."
        )
    ));

    public static final class RemoteRuleSet {
        public final String id;
        public String name;
        public String url;
        public String count;
        public String updated;

        public RemoteRuleSet(String id, String name, String url, String count, String updated) {
            this.id = id;
            this.name = name;
            this.url = url;
            this.count = count;
            this.updated = updated;
        }
    }

    public static final class V1RuntimeState {
        public String subFetchVia = "auto";
        public String subUserAgent = "flx";
        public String geoVersion = "v2026.12.24";
        public String geoAutoUpdate = "daily";
        public String geoSourceUrl = "https://rules.flx.dev/geosite-geoip.dat";
        public final List<String> remoteRuleSetUrls = new ArrayList<>();
        public final List<RemoteRuleSet> remoteRuleSets = new ArrayList<>();
        public final List<String> customRuleGroups = new ArrayList<>();
        public final java.util.Map<String, String> subUsageByGroup = new java.util.HashMap<>();
        public final java.util.Map<String, Integer> subUsagePctByGroup = new java.util.HashMap<>();
        public final java.util.Map<String, String> subSyncErrorByGroup = new java.util.HashMap<>();
        public final java.util.Map<String, List<String>> addressGroups = new java.util.LinkedHashMap<>();
        public final java.util.Map<String, List<String>> appGroups = new java.util.LinkedHashMap<>();
        public String fallbackExit = "auto";
        public String fallbackStrategy = "fastest";
        public String selfDeviceName = "";
        public boolean shieldsUp = false;
        public boolean allowExitNode = false;
        public boolean subnetSharingEnabled = false;
        public String subnetRoutes = "192.168.1.0/24";
        public String customRelayUrl = "";
        public boolean openAccessHttpEnabled = false;
        public int openAccessHttpPort = 7891;
        public int openAccessTimeoutSec = 30;
        public final List<String> openAccessLanCircles = new ArrayList<>();
        public String feedbackText = "";
        public String feedbackContact = "";
        public boolean feedbackIncludeDiag = true;
        public boolean feedbackPreviewDiag = false;
        public final List<String> feedbackScreenshots = new ArrayList<>();
        public String lastBackupStatus = "";
        public String lastRulePreviewResult = "";
    }

    public static List<HomeSummaryCell> buildHomeSummaryCells(
        boolean connected,
        String routingMode,
        boolean autoSelect,
        FlxNode activeNode,
        int totalNodes
    ) {
        String rtt = (activeNode != null && activeNode.rttMs > 0) ? (activeNode.rttMs + " ms") : "\u2014";
        String proto = activeNode != null ? activeNode.protocol.toUpperCase() : "VLESS";
        return Arrays.asList(
            new HomeSummaryCell(
                "mode",
                "Proxy Mode",
                "global".equals(routingMode) ? "Global" : "Rule",
                "global".equals(routingMode) ? "All traffic via proxy" : "Rule-based routing"
            ),
            new HomeSummaryCell(
                "scope",
                "Exit Scope",
                autoSelect ? "All Nodes" : (activeNode != null ? activeNode.iso : "Manual"),
                totalNodes + " available nodes"
            ),
            new HomeSummaryCell(
                "strategy",
                "Node Strategy",
                autoSelect ? "Fastest" : "Pinned",
                autoSelect ? "Auto pick lowest RTT" : "Fixed single node"
            ),
            new HomeSummaryCell(
                "exit",
                "Active Exit",
                connected ? (activeNode != null ? activeNode.name : "Auto") : "Off",
                connected ? (rtt + " · " + proto) : "Enable VPN to route"
            )
        );
    }

    public static String buildV1Rpc(String method, String paramsJson) {
        return "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"" + method + "\",\"params\":" + paramsJson + "}";
    }

    public static String buildRulesetUpsertRpc(String id, String name, String url) {
        return buildV1Rpc("ruleset.upsert",
            "{\"id\":\"" + id + "\",\"name\":\"" + name + "\",\"url\":\"" + url + "\"}");
    }

    public static String buildSubFetchRpc(String url, String fetchVia, String userAgent) {
        return buildV1Rpc("sub.fetch",
            "{\"url\":\"" + url + "\",\"fetch_via\":\"" + fetchVia + "\",\"user_agent\":\"" + userAgent + "\"}");
    }

    public static String buildMeshDeviceUpdateRpc(V1RuntimeState st) {
        return buildV1Rpc("mesh.device_update",
            "{\"id\":\"self\",\"shields_up\":" + st.shieldsUp
                + ",\"allow_exit_node\":" + st.allowExitNode
                + ",\"share_local_subnet\":" + st.subnetSharingEnabled
                + ",\"subnet_cidrs\":[" + (st.subnetSharingEnabled ? ("\"" + st.subnetRoutes + "\"") : "") + "]}");
    }

    public static String buildBackupExportRpc(String uri) {
        return buildBackupExportRpc(uri, "");
    }

    public static String buildBackupExportRpc(String uri, String passphrase) {
        return buildV1Rpc("backup.export", "{\"path\":\"" + uri + "\",\"passphrase\":\"" + passphrase + "\"}");
    }

    public static String buildBackupImportRpc(String uri) {
        return buildBackupImportRpc(uri, "");
    }

    public static String buildBackupImportRpc(String uri, String passphrase) {
        return buildV1Rpc("backup.import", "{\"path\":\"" + uri + "\",\"passphrase\":\"" + passphrase + "\"}");
    }

    public static String buildOpenAccessSetRpc(V1RuntimeState st) {
        return buildV1Rpc("open_access.set",
            "{\"stdio_enabled\":false,\"http_enabled\":" + st.openAccessHttpEnabled
                + ",\"http_port\":" + st.openAccessHttpPort
                + ",\"timeout_sec\":" + st.openAccessTimeoutSec + "}");
    }
}
