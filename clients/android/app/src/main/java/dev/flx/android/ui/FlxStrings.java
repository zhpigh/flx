// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Adaptive 6-locale UI string catalog (`zh-Hans`, `en`, `ja`, `ko`, `de`, `es`)
 * aligned with `flx-design.html` Mobile terminology (zero emoji, lowercase `flx`).
 */
public final class FlxStrings {
    private final String lang;
    private final Map<String, String> table;

    private FlxStrings(String lang, Map<String, String> table) {
        this.lang = lang;
        this.table = table;
    }

    public String getLang() { return lang; }

    public String t(String key) {
        String v = table.get(key);
        if (v != null) return v;
        String fallback = EN.get(key);
        return fallback != null ? fallback : key;
    }

    public static FlxStrings resolve(String preference) {
        String code = preference;
        if (code == null || "system".equals(code) || code.isEmpty()) {
            String sys = Locale.getDefault().getLanguage().toLowerCase(Locale.US);
            if (sys.startsWith("zh")) code = "zh-Hans";
            else if (sys.startsWith("ja")) code = "ja";
            else if (sys.startsWith("ko")) code = "ko";
            else if (sys.startsWith("de")) code = "de";
            else if (sys.startsWith("es")) code = "es";
            else code = "en";
        }
        if ("zh-Hans".equals(code)) return new FlxStrings("zh-Hans", ZH);
        if ("ja".equals(code)) return new FlxStrings("ja", JA);
        if ("ko".equals(code)) return new FlxStrings("ko", KO);
        if ("de".equals(code)) return new FlxStrings("de", DE);
        if ("es".equals(code)) return new FlxStrings("es", ES);
        return new FlxStrings("en", EN);
    }

    private static final Map<String, String> EN = new HashMap<>();
    private static final Map<String, String> ZH = new HashMap<>();
    private static final Map<String, String> JA = new HashMap<>();
    private static final Map<String, String> KO = new HashMap<>();
    private static final Map<String, String> DE = new HashMap<>();
    private static final Map<String, String> ES = new HashMap<>();

    static {
        put(EN, "tab.home", "Home");
        put(EN, "tab.nodes", "Proxy");
        put(EN, "tab.mesh", "Mesh");
        put(EN, "tab.feedback", "Feedback");
        put(EN, "tab.settings", "Settings");
        put(EN, "common.back", "Back");
        put(EN, "common.add", "Add");
        put(EN, "common.edit", "Edit");
        put(EN, "common.delete", "Delete");
        put(EN, "common.cancel", "Cancel");
        put(EN, "common.save", "Save");
        put(EN, "common.self", "This device");
        put(EN, "common.online", "Online");
        put(EN, "common.disabled", "Disabled");
        put(EN, "home.proxy_sec", "Proxy");
        put(EN, "home.mesh_sec", "Mesh");
        put(EN, "home.nodes_rules", "Nodes & Rules");
        put(EN, "home.manage_mesh", "Manage Mesh");
        put(EN, "home.proxy_on", "Proxy Enabled");
        put(EN, "home.proxy_off", "Proxy Off");
        put(EN, "home.proxy_off_desc", "Traffic is direct; adjust routing below anytime");
        put(EN, "home.mode_rule_desc", "Smart split by rules");
        put(EN, "home.mode_global_desc", "All traffic via proxy");
        put(EN, "home.cell_mode", "Proxy Mode");
        put(EN, "home.cell_scope", "Exit Scope");
        put(EN, "home.cell_strategy", "Strategy");
        put(EN, "home.cell_exit", "Active Exit");
        put(EN, "home.all_nodes", "All Nodes");
        put(EN, "home.strat_fastest", "Lowest RTT");
        put(EN, "home.strat_fastest_desc", "Auto pick fastest exit");
        put(EN, "home.strat_manual", "Pinned");
        put(EN, "home.strat_manual_desc", "Fixed single exit node");
        put(EN, "home.enable_to_route", "Enable proxy to route");
        put(EN, "home.mode_rule", "Rule");
        put(EN, "home.mode_global", "Global");
        put(EN, "home.ping", "Test All");
        put(EN, "proxy.sub_nodes", "Nodes");
        put(EN, "proxy.sub_rules", "Rules");
        put(EN, "nodes.title", "Add Subscription or Node");
        put(EN, "nodes.search_hint", "Search nodes, region, protocol...");
        put(EN, "nodes.input_hint", "Paste subscription URL or node URI...");
        put(EN, "nodes.import", "Import");
        put(EN, "nodes.scan_qr", "Scan QR");
        put(EN, "nodes.ping_all", "Test RTT");
        put(EN, "nodes.remove", "Remove");
        put(EN, "nodes.selected", "Active");
        put(EN, "nodes.empty", "No nodes configured yet.");
        put(EN, "nodes.qr_hint", "Paste QR text or share link directly to flx.");
        put(EN, "rules.search_hint", "Search rules or test domain (e.g. openai.com)...");
        put(EN, "rules.hit_preview", "Live Route Match");
        put(EN, "rules.custom_title", "Custom Rules");
        put(EN, "rules.add_rule", "Add Rule");
        put(EN, "rules.builtin_title", "Built-in Rule Library");
        put(EN, "rules.builtin_desc", "Default system split rules");
        put(EN, "rules.final_title", "Fallback Rule");
        put(EN, "rules.final_badge", "FINAL");
        put(EN, "mesh.default_lan", "Default LAN");
        put(EN, "mesh.all_devices", "All Devices");
        put(EN, "mesh.search_hint", "Search device or IP...");
        put(EN, "mesh.filter_all", "All");
        put(EN, "mesh.filter_online", "Online");
        put(EN, "mesh.filter_offline", "Offline");
        put(EN, "mesh.pair", "Pair");
        put(EN, "mesh.only_self", "Only this device in LAN");
        put(EN, "mesh.only_self_sub", "Pair another device running flx to form a private mesh");
        put(EN, "mesh.scan_pair", "Scan to Pair");
        put(EN, "mesh.enter_code", "Enter Code");
        put(EN, "mesh.pair_card", "Pair Peer Device");
        put(EN, "mesh.pair_hint", "flx://pair?... or host:port");
        put(EN, "mesh.pin_hint", "One-time PIN (optional)");
        put(EN, "mesh.probe_pair", "Probe & Pair");
        put(EN, "mesh.local_card", "This Device Pairing");
        put(EN, "mesh.generate_pair", "Generate Code");
        put(EN, "mesh.copy_pair", "Copy Link");
        put(EN, "mesh.transfer_card", "Direct File Transfer");
        put(EN, "mesh.send_file", "Send File");
        put(EN, "mesh.recv_file", "Receive");
        put(EN, "mesh.history", "Verified Transfers");
        put(EN, "mesh.no_transfers", "No file transfers yet.");
        put(EN, "settings.title", "Settings");
        put(EN, "settings.general", "General");
        put(EN, "settings.open_access", "Open Access");
        put(EN, "settings.permissions", "Permissions");
        put(EN, "settings.logs", "Audit Logs");
        put(EN, "settings.advanced", "Advanced");
        put(EN, "settings.about", "About");
        put(EN, "settings.language", "Language");
        put(EN, "settings.theme", "Appearance");
        put(EN, "settings.follow_system", "System");
        put(EN, "settings.theme_light", "Light");
        put(EN, "settings.theme_dark", "Dark");
        put(EN, "settings.sovereignty", "Zero-relay direct pairing, minimal VPN permissions, Apache-2.0.");
        put(EN, "settings.version", "Version");
        put(EN, "w31.active_exits", "Active Exits");
        put(EN, "w31.circle_title", "Mesh Circle");
        put(EN, "w31.vpn_share", "VPN Share");
        put(EN, "w31.new_circle", "New Isolated Circle");
        put(EN, "w31.circle_name_hint", "Circle name (e.g. Family)");
        put(EN, "w31.create_circle", "Create Circle");
        put(EN, "w31.groups_title", "Outbound Groups");
        put(EN, "w31.group_name_hint", "Group name (e.g. AI Pool)");
        put(EN, "w31.strict_hold", "StrictHold (Fail-closed)");
        put(EN, "w31.save_group", "Save Group");

        put(ZH, "tab.home", "首页");
        put(ZH, "tab.nodes", "代理");
        put(ZH, "tab.mesh", "组网");
        put(ZH, "tab.feedback", "反馈");
        put(ZH, "tab.settings", "设置");
        put(ZH, "common.back", "返回");
        put(ZH, "common.add", "添加");
        put(ZH, "common.edit", "编辑");
        put(ZH, "common.delete", "删除");
        put(ZH, "common.cancel", "取消");
        put(ZH, "common.save", "保存");
        put(ZH, "common.self", "本机");
        put(ZH, "common.online", "在线");
        put(ZH, "common.disabled", "已停用");
        put(ZH, "home.proxy_sec", "代理");
        put(ZH, "home.mesh_sec", "组网");
        put(ZH, "home.nodes_rules", "节点与规则");
        put(ZH, "home.manage_mesh", "管理组网");
        put(ZH, "home.proxy_on", "代理已开启");
        put(ZH, "home.proxy_off", "代理已关闭");
        put(ZH, "home.proxy_off_desc", "当前不经过代理，下方仍可预先调整");
        put(ZH, "home.mode_rule_desc", "按分流规则智能转发");
        put(ZH, "home.mode_global_desc", "全部流量走代理");
        put(ZH, "home.cell_mode", "代理模式");
        put(ZH, "home.cell_scope", "出口范围");
        put(ZH, "home.cell_strategy", "节点策略");
        put(ZH, "home.cell_exit", "当前出口节点");
        put(ZH, "home.all_nodes", "全部节点");
        put(ZH, "home.strat_fastest", "延迟最低");
        put(ZH, "home.strat_fastest_desc", "自动选择最快节点");
        put(ZH, "home.strat_manual", "手动固定");
        put(ZH, "home.strat_manual_desc", "固定走已指定的单节点");
        put(ZH, "home.enable_to_route", "开启代理后生效");
        put(ZH, "home.mode_rule", "规则");
        put(ZH, "home.mode_global", "全局");
        put(ZH, "home.ping", "全部测速");
        put(ZH, "proxy.sub_nodes", "节点");
        put(ZH, "proxy.sub_rules", "规则");
        put(ZH, "nodes.title", "添加订阅或节点");
        put(ZH, "nodes.search_hint", "搜索节点、地区或协议...");
        put(ZH, "nodes.input_hint", "粘贴订阅链接（http/https）或节点链接...");
        put(ZH, "nodes.import", "导入");
        put(ZH, "nodes.scan_qr", "扫码导入");
        put(ZH, "nodes.ping_all", "测速");
        put(ZH, "nodes.remove", "移除");
        put(ZH, "nodes.selected", "当前");
        put(ZH, "nodes.empty", "暂无订阅或节点");
        put(ZH, "nodes.qr_hint", "未检测到系统扫码器，可直接粘贴二维码文本或通过系统分享到 flx。");
        put(ZH, "rules.search_hint", "搜索规则或输入域名测试命中...");
        put(ZH, "rules.hit_preview", "域名命中预览");
        put(ZH, "rules.custom_title", "自定义规则");
        put(ZH, "rules.add_rule", "新增规则");
        put(ZH, "rules.builtin_title", "内置规则库");
        put(ZH, "rules.builtin_desc", "系统默认内置分流库");
        put(ZH, "rules.final_title", "兜底规则");
        put(ZH, "rules.final_badge", "兜底");
        put(ZH, "mesh.default_lan", "默认局域网");
        put(ZH, "mesh.all_devices", "全部设备");
        put(ZH, "mesh.search_hint", "搜索设备或 IP...");
        put(ZH, "mesh.filter_all", "全部");
        put(ZH, "mesh.filter_online", "在线");
        put(ZH, "mesh.filter_offline", "已断开");
        put(ZH, "mesh.pair", "配对");
        put(ZH, "mesh.only_self", "当前局域网仅有本机");
        put(ZH, "mesh.only_self_sub", "配对另一台装有 flx 的设备即可组成虚拟局域网");
        put(ZH, "mesh.scan_pair", "扫码配对");
        put(ZH, "mesh.enter_code", "输入配对码");
        put(ZH, "mesh.pair_card", "配对对方设备");
        put(ZH, "mesh.pair_hint", "粘贴 flx://pair?... 或 host:port");
        put(ZH, "mesh.pin_hint", "一次性配对 PIN（可选）");
        put(ZH, "mesh.probe_pair", "探测并配对");
        put(ZH, "mesh.local_card", "本机配对码");
        put(ZH, "mesh.generate_pair", "生成配对码");
        put(ZH, "mesh.copy_pair", "复制链接");
        put(ZH, "mesh.transfer_card", "局域网 / USB 传文件");
        put(ZH, "mesh.send_file", "发送文件");
        put(ZH, "mesh.recv_file", "接收文件");
        put(ZH, "mesh.history", "已校验传输记录");
        put(ZH, "mesh.no_transfers", "暂无文件传输记录");
        put(ZH, "settings.title", "设置");
        put(ZH, "settings.general", "通用");
        put(ZH, "settings.open_access", "开放接入");
        put(ZH, "settings.permissions", "系统权限");
        put(ZH, "settings.logs", "操作日志");
        put(ZH, "settings.advanced", "高级");
        put(ZH, "settings.about", "关于");
        put(ZH, "settings.language", "语言");
        put(ZH, "settings.theme", "外观");
        put(ZH, "settings.follow_system", "跟随系统");
        put(ZH, "settings.theme_light", "浅色");
        put(ZH, "settings.theme_dark", "深色");
        put(ZH, "settings.sovereignty", "零中继直连配对、最小权限 VPN 架构，Apache-2.0 开源协议。");
        put(ZH, "settings.version", "版本");
        put(ZH, "w31.active_exits", "并行出口");
        put(ZH, "w31.circle_title", "局域网圈子");
        put(ZH, "w31.vpn_share", "共享出口");
        put(ZH, "w31.new_circle", "新增局域网");
        put(ZH, "w31.circle_name_hint", "局域网名称（如：家庭）");
        put(ZH, "w31.create_circle", "创建局域网");
        put(ZH, "w31.groups_title", "自定义出口组");
        put(ZH, "w31.group_name_hint", "出口组名称（如：AI 节点池）");
        put(ZH, "w31.strict_hold", "StrictHold 守池（全离线阻断）");
        put(ZH, "w31.save_group", "保存出口组");

        JA.putAll(EN);
        put(JA, "tab.home", "ホーム");
        put(JA, "tab.nodes", "プロキシ");
        put(JA, "tab.mesh", "メッシュ");
        put(JA, "tab.feedback", "フィードバック");
        put(JA, "tab.settings", "設定");
        put(JA, "settings.language", "言語");
        put(JA, "settings.theme", "外観");

        KO.putAll(EN);
        put(KO, "tab.home", "홈");
        put(KO, "tab.nodes", "프록시");
        put(KO, "tab.mesh", "메시");
        put(KO, "tab.feedback", "피드백");
        put(KO, "tab.settings", "설정");
        put(KO, "settings.language", "언어");
        put(KO, "settings.theme", "테마");

        DE.putAll(EN);
        put(DE, "tab.home", "Start");
        put(DE, "tab.nodes", "Proxy");
        put(DE, "tab.mesh", "Mesh");
        put(DE, "tab.feedback", "Feedback");
        put(DE, "tab.settings", "Einstellungen");

        ES.putAll(EN);
        put(ES, "tab.home", "Inicio");
        put(ES, "tab.nodes", "Proxy");
        put(ES, "tab.mesh", "Malla");
        put(ES, "tab.feedback", "Comentarios");
        put(ES, "tab.settings", "Ajustes");
    }

    private static void put(Map<String, String> map, String k, String v) {
        map.put(k, v);
    }
}
