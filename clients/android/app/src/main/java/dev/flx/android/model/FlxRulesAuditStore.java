// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import android.content.Context;
import android.content.SharedPreferences;
import dev.flx.android.vpn.FlxRoutingEngine;
import dev.flx.android.vpn.FlxRoutingEngine.UserRule;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Persists custom routing rules (CRUD), default built-in rule library toggle,
 * fallback action, and local audit trail entries for Android Proxy/Rules and Settings/Logs.
 */
public final class FlxRulesAuditStore {
    private static final String PREFS_NAME = "flx_android_rules_audit_v1";
    private static final String KEY_RULES = "custom_rules_json";
    private static final String KEY_BUILTIN_CN = "builtin_cn_direct";
    private static final String KEY_FALLBACK = "fallback_action";
    private static final String KEY_LOGS = "audit_logs_json";

    public static final class AuditEntry {
        public final String time;
        public final String actor; // "me" | "ai" | "system" | "high" | "fail"
        public final String action;
        public final String detail;

        public AuditEntry(String time, String actor, String action, String detail) {
            this.time = time;
            this.actor = actor;
            this.action = action;
            this.detail = detail;
        }
    }

    private final SharedPreferences prefs;

    public FlxRulesAuditStore(Context ctx) {
        this.prefs = ctx.getApplicationContext().getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE);
        seedDefaultsIfNeeded();
    }

    private void seedDefaultsIfNeeded() {
        if (!prefs.contains(KEY_RULES)) {
            List<UserRule> seed = new ArrayList<>();
            seed.add(new UserRule("r-cn", "domain_suffix", "baidu.com", FlxRoutingEngine.OUTBOUND_DIRECT, true));
            seed.add(new UserRule("r-lan", "ip_cidr", "192.168.0.0/16", FlxRoutingEngine.OUTBOUND_DIRECT, true));
            seed.add(new UserRule("r-ai", "domain_suffix", "openai.com", "proxy", true));
            seed.add(new UserRule("r-gh", "domain_suffix", "github.com", "proxy", true));
            saveRules(seed);
        }
    }

    public boolean isBuiltinCnDirectEnabled() { return prefs.getBoolean(KEY_BUILTIN_CN, true); }
    public void setBuiltinCnDirectEnabled(boolean enabled) { prefs.edit().putBoolean(KEY_BUILTIN_CN, enabled).apply(); }

    public String getFallbackAction() { return prefs.getString(KEY_FALLBACK, "proxy"); }
    public void setFallbackAction(String action) { prefs.edit().putString(KEY_FALLBACK, action == null ? "proxy" : action).apply(); }

    public List<UserRule> getRules() {
        List<UserRule> out = new ArrayList<>();
        try {
            JSONArray arr = new JSONArray(prefs.getString(KEY_RULES, "[]"));
            for (int i = 0; i < arr.length(); i++) {
                JSONObject o = arr.getJSONObject(i);
                out.add(new UserRule(
                    o.optString("id", "r-" + i),
                    o.optString("matchType", "domain_suffix"),
                    o.optString("value", ""),
                    o.optString("outbound", "proxy"),
                    o.optBoolean("enabled", true)
                ));
            }
        } catch (Exception ignored) { }
        return out;
    }

    public void saveRules(List<UserRule> rules) {
        JSONArray arr = new JSONArray();
        for (UserRule r : rules) {
            JSONObject o = new JSONObject();
            try {
                o.put("id", r.id);
                o.put("matchType", r.matchType);
                o.put("value", r.value);
                o.put("outbound", r.outbound);
                o.put("enabled", r.enabled);
            } catch (Exception ignored) { }
            arr.put(o);
        }
        prefs.edit().putString(KEY_RULES, arr.toString()).apply();
    }

    public void addRule(String matchType, String value, String outbound) {
        String clean = value == null ? "" : value.trim().toLowerCase(Locale.US);
        if (clean.isEmpty()) return;
        List<UserRule> list = getRules();
        String id = "r-" + System.currentTimeMillis();
        list.add(0, new UserRule(id, matchType, clean, outbound, true));
        saveRules(list);
        appendLog("me", "rule.add", clean + " \u2192 " + outbound);
    }

    public void toggleRule(String id) {
        List<UserRule> list = getRules();
        List<UserRule> updated = new ArrayList<>();
        for (UserRule r : list) {
            if (r.id.equals(id)) {
                updated.add(new UserRule(r.id, r.matchType, r.value, r.outbound, !r.enabled));
                appendLog("me", "rule.toggle", r.value);
            } else {
                updated.add(r);
            }
        }
        saveRules(updated);
    }

    public void deleteRule(String id) {
        List<UserRule> list = getRules();
        String removed = "";
        for (UserRule r : list) if (r.id.equals(id)) removed = r.value;
        list.removeIf(r -> r.id.equals(id));
        saveRules(list);
        if (!removed.isEmpty()) appendLog("me", "rule.delete", removed);
    }

    public void updateRule(String id, String matchType, String value, String outbound) {
        String clean = value == null ? "" : value.trim().toLowerCase(Locale.US);
        if (clean.isEmpty()) return;
        List<UserRule> list = getRules();
        List<UserRule> updated = new ArrayList<>();
        for (UserRule r : list) {
            if (r.id.equals(id)) {
                updated.add(new UserRule(r.id, matchType, clean, outbound, r.enabled));
                appendLog("me", "rule.edit", clean + " \u2192 " + outbound);
            } else {
                updated.add(r);
            }
        }
        saveRules(updated);
    }

    public void moveRule(String id, int delta) {
        List<UserRule> list = getRules();
        int idx = -1;
        for (int i = 0; i < list.size(); i++) if (list.get(i).id.equals(id)) { idx = i; break; }
        int target = idx + delta;
        if (idx < 0 || target < 0 || target >= list.size()) return;
        UserRule item = list.remove(idx);
        list.add(target, item);
        saveRules(list);
    }

    public void clearAllRules() {
        saveRules(new ArrayList<>());
        appendLog("me", "rule.clear", "all");
    }

    public void syncToRouter(FlxRoutingEngine router, String activeExit) {
        if (router == null) return;
        List<UserRule> resolved = new ArrayList<>();
        for (UserRule r : getRules()) {
            String out = "proxy".equals(r.outbound)
                ? ((activeExit == null || activeExit.isEmpty()) ? "proxy" : activeExit)
                : r.outbound;
            resolved.add(new UserRule(r.id, r.matchType, r.value, out, r.enabled));
        }
        router.setUserRules(resolved);
    }

    public List<AuditEntry> getLogs() {
        List<AuditEntry> out = new ArrayList<>();
        try {
            JSONArray arr = new JSONArray(prefs.getString(KEY_LOGS, "[]"));
            for (int i = 0; i < arr.length(); i++) {
                JSONObject o = arr.getJSONObject(i);
                out.add(new AuditEntry(
                    o.optString("time", ""),
                    o.optString("actor", "system"),
                    o.optString("action", ""),
                    o.optString("detail", "")
                ));
            }
        } catch (Exception ignored) { }
        return out;
    }

    public void appendLog(String actor, String action, String detail) {
        List<AuditEntry> list = getLogs();
        String ts = new SimpleDateFormat("HH:mm:ss", Locale.US).format(new Date());
        list.add(0, new AuditEntry(ts, actor, action, detail));
        if (list.size() > 40) list = list.subList(0, 40);
        JSONArray arr = new JSONArray();
        for (AuditEntry e : list) {
            JSONObject o = new JSONObject();
            try {
                o.put("time", e.time);
                o.put("actor", e.actor);
                o.put("action", e.action);
                o.put("detail", e.detail);
            } catch (Exception ignored) { }
            arr.put(o);
        }
        prefs.edit().putString(KEY_LOGS, arr.toString()).apply();
    }

    public void clearLogs() { prefs.edit().putString(KEY_LOGS, "[]").apply(); }
}
