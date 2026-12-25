// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import android.content.Context;
import android.content.SharedPreferences;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Local SharedPreferences persistence for routing mode (`rule`|`global`), nodes, subscriptions,
 * theme, locale, startup/advanced preferences, paired peer state, and transfer history.
 */
public final class FlxStateStore {
    private static final String PREFS_NAME = "flx_android_state_v1";
    private static final String KEY_MODE = "routing_mode";
    private static final String KEY_THEME = "theme_id";
    private static final String KEY_LOCALE = "locale_id";
    private static final String KEY_SELECTED_NODE = "selected_node_id";
    private static final String KEY_NODES = "nodes_json";
    private static final String KEY_SUBS = "subs_json";
    private static final String KEY_PEER_ENDPOINT = "peer_endpoint";
    private static final String KEY_PEER_PIN = "peer_pin";
    private static final String KEY_PEER_NAME = "peer_name";
    private static final String KEY_PEER_TAG = "peer_tag";
    private static final String KEY_PEER_STATE = "peer_lifecycle_state";
    private static final String KEY_AUTO_SELECT = "auto_select_exit";
    private static final String KEY_EXIT_STRATEGY = "exit_strategy";
    private static final String KEY_EXIT_SCOPE = "exit_scope";
    private static final String KEY_RULE_GROUP = "rule_group_id";
    private static final String KEY_BG_KEEPALIVE = "bg_keepalive_connect";
    private static final String KEY_SEAMLESS_ROAM = "seamless_net_roam";
    private static final String KEY_AUTOUPDATE = "auto_check_update";
    private static final String KEY_DNS_MODE = "dns_mode";
    private static final String KEY_MIXED_PORT = "mixed_port";
    private static final String KEY_ALLOW_LAN = "allow_lan_share";
    private static final String KEY_RELAY_URL = "fallback_relay";
    private static final String KEY_DEVICE_FP = "device_pubkey_fp";
    private static final String KEY_PERM_CODE = "device_permanent_code";
    private static final String KEY_MESH_VIP = "device_mesh_vip";
    private static final String KEY_TRANSFERS = "transfers_json";

    public static final class TransferRecord {
        public final String direction;
        public final String filename;
        public final long sizeBytes;
        public final String blake3Hex;
        public final String sha256Hex;
        public final String protocol;
        public final boolean verified;
        public final long timestampMs;

        public TransferRecord(
            String direction, String filename, long sizeBytes,
            String blake3Hex, String sha256Hex, String protocol, boolean verified, long timestampMs
        ) {
            this.direction = direction;
            this.filename = filename;
            this.sizeBytes = sizeBytes;
            this.blake3Hex = blake3Hex;
            this.sha256Hex = sha256Hex;
            this.protocol = protocol;
            this.verified = verified;
            this.timestampMs = timestampMs;
        }
    }

    private final SharedPreferences prefs;

    public FlxStateStore(Context context) {
        this.prefs = context.getApplicationContext().getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE);
        seedDefaultsIfEmpty();
    }

    private void seedDefaultsIfEmpty() {
        if (!prefs.contains(KEY_NODES)) {
            List<FlxNode> defaults = new ArrayList<>();
            defaults.add(new FlxNode("jp-tokyo-01", "Tokyo Edge 01", "vless", "jp.flx.example", 443, "JP", "Default", "", 38));
            defaults.add(new FlxNode("sg-edge-01", "Singapore Edge 01", "hysteria2", "sg.flx.example", 443, "SG", "Default", "", 49));
            defaults.add(new FlxNode("us-west-01", "San Jose Edge 01", "anytls", "us.flx.example", 443, "US", "Default", "", 118));
            saveNodes(defaults);
            setSelectedNodeId("jp-tokyo-01");
        }
    }

    public String getRoutingMode() {
        String m = prefs.getString(KEY_MODE, "rule");
        if ("global".equals(m) || "direct".equals(m)) return m;
        return "rule";
    }

    public void setRoutingMode(String mode) {
        String norm = ("global".equals(mode) || "direct".equals(mode)) ? mode : "rule";
        prefs.edit().putString(KEY_MODE, norm).apply();
    }

    public String getRuleGroupId() { return prefs.getString(KEY_RULE_GROUP, "default"); }
    public void setRuleGroupId(String id) { prefs.edit().putString(KEY_RULE_GROUP, (id == null || id.isEmpty()) ? "default" : id).apply(); }

    public String getExitScope() { return prefs.getString(KEY_EXIT_SCOPE, "auto"); }
    public void setExitScope(String scope) { prefs.edit().putString(KEY_EXIT_SCOPE, (scope == null || scope.isEmpty()) ? "auto" : scope).apply(); }

    public String getExitStrategy() {
        String s = prefs.getString(KEY_EXIT_STRATEGY, "fastest");
        if ("order".equals(s) || "random".equals(s) || "manual".equals(s)) return s;
        return "fastest";
    }

    public void setExitStrategy(String strategy) {
        String norm = ("order".equals(strategy) || "random".equals(strategy) || "manual".equals(strategy)) ? strategy : "fastest";
        prefs.edit()
            .putString(KEY_EXIT_STRATEGY, norm)
            .putBoolean(KEY_AUTO_SELECT, !"manual".equals(norm))
            .apply();
    }

    public String getThemeId() { return prefs.getString(KEY_THEME, "system"); }
    public void setThemeId(String themeId) { prefs.edit().putString(KEY_THEME, themeId == null ? "system" : themeId).apply(); }

    public String getLocaleId() { return prefs.getString(KEY_LOCALE, "system"); }
    public void setLocaleId(String localeId) { prefs.edit().putString(KEY_LOCALE, localeId == null ? "system" : localeId).apply(); }

    public boolean isBgKeepAliveEnabled() { return prefs.getBoolean(KEY_BG_KEEPALIVE, true); }
    public void setBgKeepAliveEnabled(boolean on) { prefs.edit().putBoolean(KEY_BG_KEEPALIVE, on).apply(); }

    public boolean isSeamlessRoamEnabled() { return prefs.getBoolean(KEY_SEAMLESS_ROAM, true); }
    public void setSeamlessRoamEnabled(boolean on) { prefs.edit().putBoolean(KEY_SEAMLESS_ROAM, on).apply(); }

    public boolean isAutoUpdateEnabled() { return prefs.getBoolean(KEY_AUTOUPDATE, true); }
    public void setAutoUpdateEnabled(boolean on) { prefs.edit().putBoolean(KEY_AUTOUPDATE, on).apply(); }

    public String getDnsMode() { return prefs.getString(KEY_DNS_MODE, "auto"); }
    public void setDnsMode(String m) { prefs.edit().putString(KEY_DNS_MODE, m == null ? "auto" : m).apply(); }

    public String getMixedPort() { return prefs.getString(KEY_MIXED_PORT, "7890"); }
    public void setMixedPort(String port) { prefs.edit().putString(KEY_MIXED_PORT, (port == null || port.isEmpty()) ? "7890" : port).apply(); }

    public boolean isAllowLanShare() { return prefs.getBoolean(KEY_ALLOW_LAN, false); }
    public void setAllowLanShare(boolean on) { prefs.edit().putBoolean(KEY_ALLOW_LAN, on).apply(); }

    public String getFallbackRelay() { return prefs.getString(KEY_RELAY_URL, ""); }
    public void setFallbackRelay(String r) { prefs.edit().putString(KEY_RELAY_URL, r == null ? "" : r.trim()).apply(); }

    public String getSelectedNodeId() { return prefs.getString(KEY_SELECTED_NODE, "jp-tokyo-01"); }
    public void setSelectedNodeId(String nodeId) { prefs.edit().putString(KEY_SELECTED_NODE, nodeId).apply(); }

    public List<FlxNode> getNodes() {
        List<FlxNode> list = new ArrayList<>();
        try {
            JSONArray arr = new JSONArray(prefs.getString(KEY_NODES, "[]"));
            for (int i = 0; i < arr.length(); i++) list.add(FlxNode.fromJson(arr.getJSONObject(i)));
        } catch (Exception ignored) { }
        return list;
    }

    public FlxNode getSelectedNode() {
        List<FlxNode> nodes = getNodes();
        String id = getSelectedNodeId();
        for (FlxNode n : nodes) if (n.id.equals(id)) return n;
        return nodes.isEmpty() ? null : nodes.get(0);
    }

    public void saveNodes(List<FlxNode> nodes) {
        JSONArray arr = new JSONArray();
        for (FlxNode n : nodes) arr.put(n.toJson());
        prefs.edit().putString(KEY_NODES, arr.toString()).apply();
    }

    public void addNodes(List<FlxNode> incoming) {
        List<FlxNode> current = getNodes();
        for (FlxNode n : incoming) {
            current.removeIf(existing -> existing.id.equals(n.id));
            current.add(n);
        }
        saveNodes(current);
        if (!incoming.isEmpty() && getSelectedNode() == null) setSelectedNodeId(incoming.get(0).id);
    }

    public void removeNode(String nodeId) {
        List<FlxNode> current = getNodes();
        current.removeIf(n -> n.id.equals(nodeId));
        saveNodes(current);
        if (nodeId.equals(getSelectedNodeId()) && !current.isEmpty()) setSelectedNodeId(current.get(0).id);
    }

    public void removeGroup(String groupName) {
        List<FlxNode> current = getNodes();
        current.removeIf(n -> groupName.equals((n.group == null || n.group.isEmpty()) ? "Default" : n.group));
        saveNodes(current);
        if (getSelectedNode() == null && !current.isEmpty()) setSelectedNodeId(current.get(0).id);
    }

    public List<String> getSubscriptions() {
        List<String> out = new ArrayList<>();
        try {
            JSONArray arr = new JSONArray(prefs.getString(KEY_SUBS, "[]"));
            for (int i = 0; i < arr.length(); i++) out.add(arr.getString(i));
        } catch (Exception ignored) { }
        return out;
    }

    public void addSubscriptionUrl(String url) {
        List<String> subs = getSubscriptions();
        if (!subs.contains(url)) {
            subs.add(0, url);
            JSONArray arr = new JSONArray();
            for (String s : subs) arr.put(s);
            prefs.edit().putString(KEY_SUBS, arr.toString()).apply();
        }
    }

    public String getPeerEndpoint() { return prefs.getString(KEY_PEER_ENDPOINT, ""); }
    public String getPeerPin() { return prefs.getString(KEY_PEER_PIN, ""); }
    public String getPeerName() { return prefs.getString(KEY_PEER_NAME, ""); }
    public String getPeerTag() { return prefs.getString(KEY_PEER_TAG, ""); }
    public String getPeerLifecycleState() { return prefs.getString(KEY_PEER_STATE, "CONNECTED"); }
    public void setPeerLifecycleState(String state) { prefs.edit().putString(KEY_PEER_STATE, state == null ? "DISCONNECTED" : state).apply(); }

    public boolean isAutoSelectExit() { return prefs.getBoolean(KEY_AUTO_SELECT, true); }
    public void setAutoSelectExit(boolean enabled) { prefs.edit().putBoolean(KEY_AUTO_SELECT, enabled).apply(); }

    public String getOrCreateDeviceFingerprint() {
        String existing = prefs.getString(KEY_DEVICE_FP, "");
        if (existing != null && existing.length() >= 32) return existing;
        byte[] raw = new byte[16];
        new java.security.SecureRandom().nextBytes(raw);
        StringBuilder sb = new StringBuilder(32);
        for (byte b : raw) sb.append(String.format(java.util.Locale.US, "%02x", b & 0xFF));
        String created = sb.toString();
        prefs.edit().putString(KEY_DEVICE_FP, created).apply();
        return created;
    }

    public String getPermanentShortCode() { return prefs.getString(KEY_PERM_CODE, ""); }
    public String getMeshVirtualIp() { return prefs.getString(KEY_MESH_VIP, "100.64.1.10"); }

    public void savePermanentIdentity(String fp, String shortCode, String virtualIp) {
        prefs.edit()
            .putString(KEY_DEVICE_FP, fp == null ? "" : fp)
            .putString(KEY_PERM_CODE, shortCode == null ? "" : shortCode)
            .putString(KEY_MESH_VIP, virtualIp == null ? "" : virtualIp)
            .apply();
    }

    public void savePeer(String endpoint, String pin, String peerName, String tag) {
        prefs.edit()
            .putString(KEY_PEER_ENDPOINT, endpoint == null ? "" : endpoint)
            .putString(KEY_PEER_PIN, pin == null ? "" : pin)
            .putString(KEY_PEER_NAME, peerName == null ? "" : peerName)
            .putString(KEY_PEER_TAG, tag == null ? "" : tag)
            .putString(KEY_PEER_STATE, "CONNECTED")
            .apply();
    }

    public void forgetSavedPeer() {
        prefs.edit()
            .remove(KEY_PEER_ENDPOINT)
            .remove(KEY_PEER_PIN)
            .remove(KEY_PEER_NAME)
            .remove(KEY_PEER_TAG)
            .putString(KEY_PEER_STATE, "FORGOTTEN")
            .apply();
    }

    public List<TransferRecord> getTransfers() {
        List<TransferRecord> out = new ArrayList<>();
        try {
            JSONArray arr = new JSONArray(prefs.getString(KEY_TRANSFERS, "[]"));
            for (int i = 0; i < arr.length(); i++) {
                JSONObject o = arr.getJSONObject(i);
                out.add(new TransferRecord(
                    o.optString("direction", "recv"),
                    o.optString("filename", "file"),
                    o.optLong("sizeBytes", 0L),
                    o.optString("blake3Hex", ""),
                    o.optString("sha256Hex", ""),
                    o.optString("protocol", "web_share"),
                    o.optBoolean("verified", true),
                    o.optLong("timestampMs", 0L)
                ));
            }
        } catch (Exception ignored) { }
        return out;
    }

    public void addTransfer(TransferRecord rec) {
        List<TransferRecord> list = getTransfers();
        list.add(0, rec);
        if (list.size() > 16) list = list.subList(0, 16);
        JSONArray arr = new JSONArray();
        for (TransferRecord r : list) {
            JSONObject o = new JSONObject();
            try {
                o.put("direction", r.direction);
                o.put("filename", r.filename);
                o.put("sizeBytes", r.sizeBytes);
                o.put("blake3Hex", r.blake3Hex);
                o.put("sha256Hex", r.sha256Hex);
                o.put("protocol", r.protocol);
                o.put("verified", r.verified);
                o.put("timestampMs", r.timestampMs);
            } catch (Exception ignored) { }
            arr.put(o);
        }
        prefs.edit().putString(KEY_TRANSFERS, arr.toString()).apply();
    }
}
