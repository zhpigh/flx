// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Dynamic-pack-backed UI string catalog exposing all 30 options (`system` + 29 languages)
 * aligned 1:1 with `flx-design.html` (`FLX_LANG_OPTS`). Built-in APK tables contain strictly
 * `zh-CN` (`zh-Hans`) and `en`; the other 27 languages load dynamically on demand with silent
 * English fallback on failure.
 */
public final class FlxStrings {
    public static final String[][] LOCALE_OPTIONS = {
        {"system", "System"},
        {"zh-CN", "\u7B80\u4F53\u4E2D\u6587"},
        {"zh-TW", "\u7E41\u9AD4\u4E2D\u6587"},
        {"en", "English"},
        {"ja", "\u65E5\u672C\u8A9E"},
        {"ko", "\uD55C\uAD6D\uC5B4"},
        {"fr", "Fran\u00E7ais"},
        {"de", "Deutsch"},
        {"es", "Espa\u00F1ol"},
        {"pt", "Portugu\u00EAs"},
        {"it", "Italiano"},
        {"nl", "Nederlands"},
        {"ru", "\u0420\u0443\u0441\u0441\u043A\u0438\u0439"},
        {"uk", "\u0423\u043A\u0440\u0430\u0457\u043D\u0441\u044C\u043A\u0430"},
        {"pl", "Polski"},
        {"tr", "T\u00FCrk\u00E7e"},
        {"ar", "\u0627\u0644\u0639\u0631\u0628\u064A\u0629"},
        {"fa", "\u0641\u0627\u0631\u0633\u06CC"},
        {"he", "\u05E2\u05D1\u05E8\u05D9\u05EA"},
        {"hi", "\u0939\u093F\u0928\u094D\u0926\u0940"},
        {"th", "\u0E44\u0E17\u0E22"},
        {"vi", "Ti\u1EBFng Vi\u1EC7t"},
        {"id", "Bahasa Indonesia"},
        {"ms", "Bahasa Melayu"},
        {"sv", "Svenska"},
        {"da", "Dansk"},
        {"nb", "Norsk"},
        {"fi", "Suomi"},
        {"cs", "\u010Ce\u0161tina"},
        {"el", "\u0395\u03BB\u03BB\u03B7\u03BD\u03B9\u03BA\u03AC"}
    };

    private static final String[] NON_ZH_PREFIXES = {
        "en", "ja", "ko", "fr", "de", "es", "pt", "it", "nl", "ru", "uk", "pl", "tr",
        "ar", "fa", "he", "hi", "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el"
    };

    private final String lang;
    private final boolean rtl;
    private final Map<String, String> table;

    private FlxStrings(String lang, boolean rtl, Map<String, String> table) {
        this.lang = lang;
        this.rtl = rtl;
        this.table = table;
    }

    public String getLang() { return lang; }
    public boolean isRtl() { return rtl; }

    public String t(String key) {
        String v = table.get(key);
        if (v != null && (!v.isEmpty() || "home.nodes_prefix".equals(key))) return v;
        String fallback = EN.get(key);
        return fallback != null ? fallback : key;
    }

    public String localeDisplayName(String code) {
        String canon = normalizePreferenceCode(code);
        if ("system".equals(canon)) return t("settings.theme_system");
        return nativeName(canon);
    }

    public static String nativeName(String code) {
        String canon = normalizePreferenceCode(code);
        for (String[] opt : LOCALE_OPTIONS) {
            if (opt[0].equals(canon)) return opt[1];
        }
        return code == null ? "System" : code;
    }

    public static String normalizePreferenceCode(String raw) {
        if (raw == null || raw.trim().isEmpty()) return "system";
        String norm = raw.trim().toLowerCase(Locale.US).replace('_', '-');
        if ("system".equals(norm) || "auto".equals(norm)) return "system";
        if (norm.startsWith("zh-hant") || norm.startsWith("zh-tw") || norm.startsWith("zh-hk") || norm.startsWith("zh-mo")) {
            return "zh-TW";
        }
        if ("zh".equals(norm) || norm.startsWith("zh-hans") || norm.startsWith("zh-cn") || norm.startsWith("zh-sg")) {
            return "zh-CN";
        }
        if ("no".equals(norm) || norm.startsWith("no-") || "nn".equals(norm) || norm.startsWith("nn-")) return "nb";
        if ("iw".equals(norm) || norm.startsWith("iw-")) return "he";
        if ("in".equals(norm) || norm.startsWith("in-")) return "id";
        for (String pfx : NON_ZH_PREFIXES) {
            if (pfx.equals(norm) || norm.startsWith(pfx + "-")) return pfx;
        }
        return "system";
    }

    public static String normalizeConcreteCode(String raw) {
        String pref = normalizePreferenceCode(raw);
        return "system".equals(pref) ? "en" : pref;
    }

    public static String detectSystemConcreteCode() {
        Locale loc = Locale.getDefault();
        String tag = loc.toLanguageTag();
        String norm = normalizePreferenceCode(tag);
        if (!"system".equals(norm)) return norm;
        String lang = loc.getLanguage().toLowerCase(Locale.US);
        String country = loc.getCountry().toUpperCase(Locale.US);
        if (lang.startsWith("zh")) {
            return ("TW".equals(country) || "HK".equals(country) || "MO".equals(country)) ? "zh-TW" : "zh-CN";
        }
        return normalizeConcreteCode(lang);
    }

    public static String resolveConcreteCode(String preference) {
        String pref = normalizePreferenceCode(preference);
        return "system".equals(pref) ? detectSystemConcreteCode() : pref;
    }

    public static FlxStrings resolve(String preference) {
        String code = resolveConcreteCode(preference);
        if ("zh-CN".equals(code)) return new FlxStrings("zh-CN", false, ZH);
        if ("en".equals(code)) return new FlxStrings("en", false, EN);
        FlxStringsExtra.DynamicPack dyn = FlxStringsExtra.getCachedPack(code);
        if (dyn != null) return new FlxStrings(dyn.code, dyn.rtl, dyn.table);
        return new FlxStrings("en", false, EN);
    }

    static final Map<String, String> EN = new HashMap<>();
    static final Map<String, String> ZH = new HashMap<>();

    static {
        initEn(EN);
        FlxStringsZh.initZh(ZH);
    }

    private static void p(Map<String, String> m, String k, String v) { m.put(k, v); }

    private static void initEn(Map<String, String> m) {
        p(m, "tab.home", "Home");
        p(m, "tab.nodes", "Proxy");
        p(m, "tab.mesh", "Mesh");
        p(m, "tab.feedback", "Feedback");
        p(m, "tab.settings", "Settings");
        p(m, "common.back", "Back");
        p(m, "common.add", "Add");
        p(m, "common.edit", "Edit");
        p(m, "common.delete", "Delete");
        p(m, "common.cancel", "Cancel");
        p(m, "common.save", "Save");
        p(m, "common.copy", "Copy");
        p(m, "common.copied", "Copied");
        p(m, "common.self", "This device");
        p(m, "common.online", "Online");
        p(m, "common.disabled", "Off");
        p(m, "common.enabled", "Enabled");
        p(m, "common.default", "Default");
        p(m, "home.proxy_sec", "Proxy");
        p(m, "home.mesh_sec", "Mesh");
        p(m, "home.nodes_rules", "Nodes & Rules");
        p(m, "home.manage_mesh", "Manage Mesh");
        p(m, "home.proxy_on", "Proxy Enabled");
        p(m, "home.proxy_off", "Proxy Off");
        p(m, "home.proxy_off_desc", "Traffic is direct; adjust settings below anytime");
        p(m, "home.mode_rule", "Rule");
        p(m, "home.mode_rule_full", "Rule \u00B7 Default");
        p(m, "home.mode_rule_desc", "Smart split by rules");
        p(m, "home.mode_global", "Global");
        p(m, "home.mode_global_desc", "All traffic via proxy");
        p(m, "home.mode_sheet_title", "Proxy Mode & Rule Group");
        p(m, "home.cell_mode", "Proxy Mode");
        p(m, "home.cell_scope", "Exit Scope");
        p(m, "home.cell_strategy", "Node Strategy");
        p(m, "home.cell_exit", "Active Exit");
        p(m, "home.all_nodes", "All Nodes");
        p(m, "home.strat_fastest", "Lowest RTT");
        p(m, "home.strat_fastest_desc", "Auto pick fastest exit");
        p(m, "home.strat_manual", "Pinned");
        p(m, "home.strat_manual_desc", "Fixed single exit node");
        p(m, "home.enable_to_route", "Enable proxy to route");
        p(m, "home.off_short", "Off");
        p(m, "home.rules_suffix", " split rules");
        p(m, "home.nodes_prefix", "");
        p(m, "home.nodes_suffix", " available nodes");
        p(m, "home.ping", "Test All");
        p(m, "proxy.sub_nodes", "Nodes");
        p(m, "proxy.sub_rules", "Rules");
        p(m, "nodes.title", "Add Subscription or Node");
        p(m, "nodes.sub_desc", "Supports subscription URLs, VLESS / Hysteria2 / AnyTLS links. Parsed locally.");
        p(m, "nodes.filter_all", "All Subs");
        p(m, "nodes.sort_default", "Default");
        p(m, "nodes.sort_rtt", "Latency");
        p(m, "nodes.sort_name", "Name");
        p(m, "nodes.search_hint", "Search subscriptions or nodes...");
        p(m, "nodes.input_hint", "Paste subscription URL or node URI...");
        p(m, "nodes.import", "Import & Test");
        p(m, "nodes.scan_qr", "Scan QR");
        p(m, "nodes.ping_all", "Test All");
        p(m, "nodes.refresh_all", "Refresh All");
        p(m, "nodes.set_exit", "Set as Exit");
        p(m, "nodes.exit_tag", "Exit");
        p(m, "nodes.count_suffix", " nodes");
        p(m, "nodes.default_sub", "Default Subscription");
        p(m, "nodes.manual_sub", "Manual Nodes");
        p(m, "nodes.usage_meta", "12.4 / 100 GB \u00B7 30d left");
        p(m, "nodes.timeout", "Timeout");
        p(m, "nodes.remove", "Remove");
        p(m, "nodes.empty", "No subscriptions or nodes yet");
        p(m, "nodes.empty_sub", "Import a subscription URL or add a node to start proxying");
        p(m, "nodes.qr_hint", "Paste QR content or share a link directly to flx.");
        p(m, "rules.group_default", "Default Rules");
        p(m, "rules.search_hint", "Search rules, domains, apps or nodes...");
        p(m, "rules.filter_all", "All");
        p(m, "rules.out_proxy", "Proxy");
        p(m, "rules.out_direct", "Direct");
        p(m, "rules.out_reject", "Block");
        p(m, "rules.hit_preview", "Domain Match Preview");
        p(m, "rules.create_rule_short", "+ Rule");
        p(m, "rules.add_rule", "Add Rule");
        p(m, "rules.name_hint", "Rule name (optional)");
        p(m, "rules.addr_hint", "Domain or CIDR (e.g. google.com)");
        p(m, "rules.addr_tag", "Addr");
        p(m, "rules.cn_title", "Domestic Websites");
        p(m, "rules.sensitive_title", "Sensitive Direct (Banking & LAN)");
        p(m, "rules.ai_title", "AI & Dev Services");
        p(m, "rules.github_title", "GitHub");
        p(m, "rules.auto_fast", "Auto Fastest");
        p(m, "rules.final_title", "Fallback Rule");
        p(m, "rules.geo_footer", "Built-in Rule DB (GeoSite / GeoIP) \u00B7 v2026.12.24");
        p(m, "rules.manage", "Manage");
        p(m, "rules.check_update", "Update");
        p(m, "rules.updated_toast", "Rule database is up to date");
        p(m, "mesh.default_lan", "Default LAN");
        p(m, "mesh.all_devices", "All Devices");
        p(m, "mesh.search_hint", "Search device name or IP...");
        p(m, "mesh.filter_all", "All");
        p(m, "mesh.filter_online", "Online");
        p(m, "mesh.filter_offline", "Offline");
        p(m, "mesh.summary_fmt", "%d devices \u00B7 %d online \u00B7 %d LAN");
        p(m, "mesh.pair", "Pair");
        p(m, "mesh.only_self", "Only this device in LAN");
        p(m, "mesh.only_self_sub", "Pair another device running flx to form a private virtual LAN");
        p(m, "mesh.pair_new", "Pair New Device");
        p(m, "mesh.enter_code", "Enter Pairing Code");
        p(m, "mesh.pair_sheet_gen", "Pair New Device");
        p(m, "mesh.pair_sheet_in", "Enter Pairing Code");
        p(m, "mesh.pair_hint", "Paste flx://pair?... or host:port");
        p(m, "mesh.pin_hint", "One-time PIN (optional)");
        p(m, "mesh.probe_pair", "Connect & Pair");
        p(m, "mesh.generate_pair", "Generate Code");
        p(m, "mesh.copy_pair", "Copy Link");
        p(m, "mesh.send_file", "Send File");
        p(m, "mesh.copied_ip", "Copied IP: ");
        p(m, "settings.title", "Settings");
        p(m, "settings.general", "General");
        p(m, "settings.open_access", "Open Access");
        p(m, "settings.permissions", "Permissions");
        p(m, "settings.logs", "Activity Logs");
        p(m, "settings.advanced", "Advanced");
        p(m, "settings.about", "About");
        p(m, "settings.sec_appearance", "Appearance & Language");
        p(m, "settings.sec_startup", "Startup & Updates");
        p(m, "settings.theme", "Appearance");
        p(m, "settings.theme_system", "System");
        p(m, "settings.theme_light", "Light");
        p(m, "settings.theme_dark", "Dark");
        p(m, "settings.language", "Language");
        p(m, "settings.autostart", "Start on Boot");
        p(m, "settings.autostart_sub", "Restore proxy and mesh automatically after reboot");
        p(m, "settings.autoupdate", "Auto Check Updates");
        p(m, "settings.autoupdate_sub", "Notify when a new flx release is available");
        p(m, "set.oa_sub", "Securely expose flx capabilities via local HTTP to AI clients on this device or virtual LAN.");
        p(m, "set.oa_sec", "MCP Access");
        p(m, "set.oa_http", "HTTP Interface");
        p(m, "set.oa_http_sub", "Localhost only by default; optional virtual LAN allowlist");
        p(m, "set.oa_timeout", "Call Timeout (sec)");
        p(m, "set.oa_addr", "Listen Address");
        p(m, "set.perm_refresh", "Refresh");
        p(m, "set.perm_sub", "Only requested when needed; never interrupts on launch.");
        p(m, "set.perm_granted", "Granted");
        p(m, "set.perm_grant", "Grant \u2197");
        p(m, "set.perm_vpn_t", "VPN Tunnel");
        p(m, "set.perm_vpn_d", "Create virtual interface for proxy routing and direct mesh");
        p(m, "set.perm_lan_t", "Local Network");
        p(m, "set.perm_lan_d", "Discover nearby devices on the same Wi-Fi for direct links");
        p(m, "set.perm_bg_t", "Background Running");
        p(m, "set.perm_bg_d", "Keep mesh and proxy stable when locked or minimized");
        p(m, "set.perm_cam_t", "Camera");
        p(m, "set.perm_cam_d", "Scan subscription QR codes or peer pairing QR codes");
        p(m, "set.perm_not_t", "Notifications");
        p(m, "set.perm_not_d", "Show tunnel status, pairing confirmations and traffic alerts");
        p(m, "set.logs_export", "Export");
        p(m, "set.logs_sub", "Only local state changes are recorded; private info is hidden.");
        p(m, "set.logs_search", "Search activity logs...");
        p(m, "set.logs_f_all", "All");
        p(m, "set.logs_f_ai", "AI Only");
        p(m, "set.logs_f_me", "Human");
        p(m, "set.logs_f_high", "High Risk");
        p(m, "set.logs_f_fail", "Failed");
        p(m, "set.logs_empty", "No matching activity logs");
        p(m, "set.logs_exported", "Sanitized activity log copied");
        p(m, "set.adv_sub", "Keep defaults for daily use; adjust only in special network environments.");
        p(m, "set.adv_sec_net", "Network & Proxy");
        p(m, "set.adv_dns", "Encrypted DNS");
        p(m, "set.adv_dns_auto", "Auto (Recommended)");
        p(m, "set.adv_dns_doh", "Force DoH");
        p(m, "set.adv_dns_sys", "System");
        p(m, "set.adv_relay", "Fallback Relay");
        p(m, "set.adv_relay_hint", "Auto if empty");
        p(m, "set.adv_lan_share", "Allow Wi-Fi devices without flx via this port");
        p(m, "set.adv_port", "Local Proxy Port");
        p(m, "set.adv_sec_bak", "Backup & Reset");
        p(m, "set.adv_bak_t", "Encrypted Backup & Migration");
        p(m, "set.adv_export", "Export");
        p(m, "set.adv_import", "Import");
        p(m, "set.adv_reset", "Reset Preferences");
        p(m, "set.adv_reset_btn", "Restore Defaults");
        p(m, "set.about_tagline", "Cross-platform proxy & private device mesh");
        p(m, "set.about_ver", "Version");
        p(m, "set.about_check", "Check Update");
        p(m, "set.about_latest", "Up to date");
        p(m, "set.about_privacy", "Privacy");
        p(m, "set.about_privacy_val", "Local-first \u00B7 Zero traffic logs");
        p(m, "set.about_lic", "License");
        p(m, "set.about_home", "Homepage");
        p(m, "set.about_fb", "Feedback");
        p(m, "set.about_fb_btn", "Submit Feedback");
        p(m, "fb.title", "Feedback");
        p(m, "fb.desc", "Sent only when you tap submit. Diagnostic info is sanitized locally.");
        p(m, "fb.hint", "Describe your issue or suggestion...");
        p(m, "fb.contact", "Contact (optional)");
        p(m, "fb.diag_title", "Attach basic runtime info (auto-sanitized)");
        p(m, "fb.diag_view", "View");
        p(m, "fb.diag_hide", "Hide");
        p(m, "fb.submit_btn", "Submit Feedback");
        p(m, "fb.sent_toast", "Feedback sent, thank you");
        p(m, "common.unavailable", "Unavailable");
        p(m, "settings.lang_loading", "Loading language pack\u2026");
        p(m, "settings.lang_loading_short", "Loading\u2026");
        p(m, "settings.lang_loading_fmt", "Loading %s language pack\u2026");
        p(m, "w30.feedback_title", "Sovereign Feedback");
        p(m, "w30.feedback_subtitle", "Zero silent reporting. Mandatory local redaction preview & explicit consent.");
        p(m, "w30.summary_hint", "Describe your issue summary\u2026");
        p(m, "w30.generate_preview", "Generate Sanitized Preview");
        p(m, "w30.consent_confirm", "I reviewed the sanitized preview and consent to submit");
        p(m, "w30.route_relay", "1. Anonymous Relay");
        p(m, "w30.route_github", "2. GitHub Issue");
        p(m, "w30.route_mail", "3. Copy Email Bundle");
        p(m, "w31.active_exits", "Active Exits");
        p(m, "w31.circle_title", "Mesh Circle (Hard Isolation)");
        p(m, "w31.vpn_share", "Per-Circle VPN Share");
        p(m, "w31.new_circle", "New Isolated Circle");
        p(m, "w31.circle_name_hint", "Circle name");
        p(m, "w31.create_circle", "Create");
        p(m, "w31.groups_title", "Custom Outbound Groups");
        p(m, "w31.group_name_hint", "Group name");
        p(m, "w31.strict_hold", "StrictHold (Fail-closed when offline)");
        p(m, "w31.save_group", "Save Group");
        p(m, "w31.select_node_hint", "Select at least one node");
        p(m, "log.ffi_probe", "Core engine ready");
        p(m, "log.theme_set", "Changed appearance theme");
        p(m, "log.locale_set", "Changed display language");
        p(m, "log.mode_set", "Changed proxy mode");
        p(m, "log.nodes_import", "Imported subscription or nodes");
        p(m, "log.node_select", "Switched exit node");
        p(m, "log.node_remove", "Removed proxy node");
        p(m, "log.rule_add", "Added routing rule");
        p(m, "log.rule_toggle", "Toggled routing rule");
        p(m, "log.rule_delete", "Deleted routing rule");
        p(m, "log.default", "Updated local settings");
        p(m, "log.source_local", "Local action");
    }
}
