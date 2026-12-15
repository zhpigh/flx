// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Adaptive 6-locale UI string catalog (`zh-Hans`, `en`, `ja`, `ko`, `de`, `es`) with automatic
 * system locale resolution. Strictly zero emoji and zero external brand names.
 */
public final class FlxStrings {
    private final String lang;
    private final Map<String, String> table;

    private FlxStrings(String lang, Map<String, String> table) {
        this.lang = lang;
        this.table = table;
    }

    public String getLang() {
        return lang;
    }

    public String t(String key) {
        String v = table.get(key);
        if (v != null) {
            return v;
        }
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
        put(EN, "tab.nodes", "Nodes");
        put(EN, "tab.mesh", "Mesh");
        put(EN, "tab.settings", "Settings");
        put(EN, "home.connected", "Connected");
        put(EN, "home.disconnected", "Disconnected");
        put(EN, "home.connect", "Connect");
        put(EN, "home.disconnect", "Disconnect");
        put(EN, "home.mode_label", "Routing Mode");
        put(EN, "home.mode_rule", "Rule");
        put(EN, "home.mode_global", "Global");
        put(EN, "home.vpn_hint", "Tap Connect to authorize Android VpnService (Fake-IP 198.18.0.1/15).");
        put(EN, "home.active_node", "Active Exit");
        put(EN, "home.ping", "Test RTT");
        put(EN, "home.tunnel_detail", "TUN Interface");
        put(EN, "nodes.title", "Nodes & Subscriptions");
        put(EN, "nodes.input_hint", "Paste subscription URL (http/https) or node link...");
        put(EN, "nodes.import", "Import");
        put(EN, "nodes.scan_qr", "Scan QR");
        put(EN, "nodes.ping_all", "Test Latency");
        put(EN, "nodes.remove", "Remove");
        put(EN, "nodes.selected", "Active");
        put(EN, "nodes.empty", "No nodes configured yet.");
        put(EN, "nodes.qr_hint", "No external QR scanner found. Paste scanned link or share to flx.");
        put(EN, "mesh.title", "Sovereign Mesh & Transfer");
        put(EN, "mesh.subtitle", "Zero relay config. Direct LAN / USB pairing with BLAKE3 + SHA-256 verification.");
        put(EN, "mesh.pair_card", "Pair Peer Device");
        put(EN, "mesh.pair_hint", "flx://pair?... or host:port (e.g. 127.0.0.1:18443)");
        put(EN, "mesh.pin_hint", "One-time PIN (optional)");
        put(EN, "mesh.probe_pair", "Probe & Pair");
        put(EN, "mesh.local_card", "This Device Pairing");
        put(EN, "mesh.generate_pair", "Generate Pairing");
        put(EN, "mesh.copy_pair", "Copy Link");
        put(EN, "mesh.transfer_card", "Wireless / USB File Transfer");
        put(EN, "mesh.send_file", "Send Phone File");
        put(EN, "mesh.recv_file", "Receive from Peer");
        put(EN, "mesh.history", "Verified Transfers");
        put(EN, "mesh.no_transfers", "No file transfers yet.");
        put(EN, "settings.title", "Settings");
        put(EN, "settings.language", "Language");
        put(EN, "settings.theme", "Appearance");
        put(EN, "settings.follow_system", "Follow System");
        put(EN, "settings.sovereignty", "Zero-relay direct pairing, strict minimal VPN permissions, Apache-2.0.");
        put(EN, "settings.version", "Version");

        put(ZH, "tab.home", "首页");
        put(ZH, "tab.nodes", "节点");
        put(ZH, "tab.mesh", "畅联");
        put(ZH, "tab.settings", "设置");
        put(ZH, "home.connected", "已连接");
        put(ZH, "home.disconnected", "未连接");
        put(ZH, "home.connect", "开启连接");
        put(ZH, "home.disconnect", "断开连接");
        put(ZH, "home.mode_label", "分流模式");
        put(ZH, "home.mode_rule", "规则");
        put(ZH, "home.mode_global", "全局");
        put(ZH, "home.vpn_hint", "点击开启后按系统引导授予 Android VPN 隧道权限（Fake-IP 198.18.0.1/15）。");
        put(ZH, "home.active_node", "当前出口节点");
        put(ZH, "home.ping", "测速");
        put(ZH, "home.tunnel_detail", "隧道状态");
        put(ZH, "nodes.title", "节点与订阅");
        put(ZH, "nodes.input_hint", "粘贴订阅链接（http/https）或节点分享链接...");
        put(ZH, "nodes.import", "导入");
        put(ZH, "nodes.scan_qr", "扫码导入");
        put(ZH, "nodes.ping_all", "批量测速");
        put(ZH, "nodes.remove", "移除");
        put(ZH, "nodes.selected", "当前");
        put(ZH, "nodes.empty", "暂无节点，请粘贴订阅或节点链接导入。");
        put(ZH, "nodes.qr_hint", "未检测到系统扫码器，可直接粘贴二维码文本或通过系统分享到 flx。");
        put(ZH, "mesh.title", "自由畅联与无线传文件");
        put(ZH, "mesh.subtitle", "零中继服务器配置，局域网 / USB 双模式直连配对，BLAKE3 + SHA-256 逐字节校验。");
        put(ZH, "mesh.pair_card", "连接对方设备");
        put(ZH, "mesh.pair_hint", "粘贴 flx://pair?... 或局域网/USB 地址（如 127.0.0.1:18443）");
        put(ZH, "mesh.pin_hint", "一次性配对 PIN（可选）");
        put(ZH, "mesh.probe_pair", "探测并配对");
        put(ZH, "mesh.local_card", "本机配对信息");
        put(ZH, "mesh.generate_pair", "生成配对码");
        put(ZH, "mesh.copy_pair", "复制链接");
        put(ZH, "mesh.transfer_card", "一键收发文件");
        put(ZH, "mesh.send_file", "发送手机文件");
        put(ZH, "mesh.recv_file", "接收 Mac 文件");
        put(ZH, "mesh.history", "已校验传输记录");
        put(ZH, "mesh.no_transfers", "暂无文件传输记录。");
        put(ZH, "settings.title", "设置");
        put(ZH, "settings.language", "语言");
        put(ZH, "settings.theme", "外观主题");
        put(ZH, "settings.follow_system", "跟随系统");
        put(ZH, "settings.sovereignty", "零中继直连配对、最小权限 VPN 架构，Apache-2.0 开源协议。");
        put(ZH, "settings.version", "版本");

        JA.putAll(EN);
        put(JA, "tab.home", "ホーム");
        put(JA, "tab.nodes", "ノード");
        put(JA, "tab.mesh", "メッシュ");
        put(JA, "tab.settings", "設定");
        put(JA, "home.connected", "接続済み");
        put(JA, "home.disconnected", "未接続");
        put(JA, "home.connect", "接続");
        put(JA, "home.disconnect", "切断");
        put(JA, "home.mode_rule", "ルール");
        put(JA, "home.mode_global", "グローバル");
        put(JA, "nodes.remove", "削除");
        put(JA, "settings.language", "言語");
        put(JA, "settings.theme", "外観");
        put(JA, "settings.follow_system", "システム設定に従う");

        KO.putAll(EN);
        put(KO, "tab.home", "홈");
        put(KO, "tab.nodes", "노드");
        put(KO, "tab.mesh", "메시");
        put(KO, "tab.settings", "설정");
        put(KO, "home.connected", "연결됨");
        put(KO, "home.disconnected", "연결 안 됨");
        put(KO, "home.connect", "연결");
        put(KO, "home.disconnect", "연결 해제");
        put(KO, "home.mode_rule", "규칙");
        put(KO, "home.mode_global", "글로벌");
        put(KO, "nodes.remove", "제거");
        put(KO, "settings.language", "언어");
        put(KO, "settings.theme", "테마");

        DE.putAll(EN);
        put(DE, "tab.home", "Start");
        put(DE, "tab.nodes", "Knoten");
        put(DE, "tab.mesh", "Mesh");
        put(DE, "tab.settings", "Einstellungen");
        put(DE, "home.connected", "Verbunden");
        put(DE, "home.disconnected", "Getrennt");
        put(DE, "home.connect", "Verbinden");
        put(DE, "home.disconnect", "Trennen");
        put(DE, "home.mode_rule", "Regel");
        put(DE, "home.mode_global", "Global");
        put(DE, "nodes.remove", "Entfernen");
        put(DE, "settings.language", "Sprache");
        put(DE, "settings.theme", "Design");

        ES.putAll(EN);
        put(ES, "tab.home", "Inicio");
        put(ES, "tab.nodes", "Nodos");
        put(ES, "tab.mesh", "Malla");
        put(ES, "tab.settings", "Ajustes");
        put(ES, "home.connected", "Conectado");
        put(ES, "home.disconnected", "Desconectado");
        put(ES, "home.connect", "Conectar");
        put(ES, "home.disconnect", "Desconectar");
        put(ES, "home.mode_rule", "Regla");
        put(ES, "home.mode_global", "Global");
        put(ES, "nodes.remove", "Quitar");
        put(ES, "settings.language", "Idioma");
        put(ES, "settings.theme", "Apariencia");
    }

    private static void put(Map<String, String> map, String k, String v) {
        map.put(k, v);
    }
}
