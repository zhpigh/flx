// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.mesh;

import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxJsonLite;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Pattern;

/**
 * Real LAN nearby device discovery (`mesh.nearby_discover`) + deterministic 6-digit SAS (`mesh.sas_code`)
 * + mgo-aligned input auto-classifier and 5-category Connection Help models for Android.
 */
public final class FlxNearbyDiscoveryBridge {
    private static final Pattern SHORT_CODE_RE = Pattern.compile("^FLX-[A-Z0-9]{4}-[A-Z0-9]{4}$", Pattern.CASE_INSENSITIVE);
    private static final Pattern CIDR_RE = Pattern.compile("^\\d{1,3}(\\.\\d{1,3}){3}/\\d{1,2}$");
    private static final Pattern LAN_IP_RE = Pattern.compile("^\\d{1,3}(\\.\\d{1,3}){3}(:\\d+)?$");

    private static volatile long sharedEngineHandle = 0L;

    public static final class NearbyDevice {
        public final String nodeId;
        public final String displayName;
        public final String osKind;
        public final String pubkeyHex;
        public final String pubkeyFingerprint;
        public final String lanIp;
        public final int port;
        public final boolean trusted;
        public final String source;
        public final String sasCode;

        public NearbyDevice(
            String nodeId, String displayName, String osKind, String pubkeyHex,
            String pubkeyFingerprint, String lanIp, int port, boolean trusted,
            String source, String sasCode
        ) {
            this.nodeId = nodeId;
            this.displayName = displayName;
            this.osKind = osKind;
            this.pubkeyHex = pubkeyHex;
            this.pubkeyFingerprint = pubkeyFingerprint;
            this.lanIp = lanIp;
            this.port = port;
            this.trusted = trusted;
            this.source = source;
            this.sasCode = sasCode;
        }
    }

    public static final class PairInputMatch {
        public final String kind;
        public final String badgeZh;
        public final String badgeEn;

        public PairInputMatch(String kind, String badgeZh, String badgeEn) {
            this.kind = kind;
            this.badgeZh = badgeZh;
            this.badgeEn = badgeEn;
        }
    }

    public static final class HelpCategory {
        public final String id;
        public final String titleZh;
        public final String titleEn;
        public final String descZh;
        public final String descEn;
        public final String[] stepsZh;
        public final String[] stepsEn;
        public final String cliCommand;
        public final String dockerCommand;

        public HelpCategory(
            String id, String titleZh, String titleEn, String descZh, String descEn,
            String[] stepsZh, String[] stepsEn, String cliCommand, String dockerCommand
        ) {
            this.id = id;
            this.titleZh = titleZh;
            this.titleEn = titleEn;
            this.descZh = descZh;
            this.descEn = descEn;
            this.stepsZh = stepsZh;
            this.stepsEn = stepsEn;
            this.cliCommand = cliCommand;
            this.dockerCommand = dockerCommand;
        }
    }

    private FlxNearbyDiscoveryBridge() { }

    private static long ensureEngine() {
        long h = sharedEngineHandle;
        if (h != 0L) return h;
        synchronized (FlxNearbyDiscoveryBridge.class) {
            if (sharedEngineHandle == 0L && FlxFfiBridge.isNativeAvailable()) {
                sharedEngineHandle = FlxFfiBridge.createEngineOrFallback("{}");
            }
            return sharedEngineHandle;
        }
    }

    public static List<NearbyDevice> discoverNearby(int timeoutMs) {
        List<NearbyDevice> out = new ArrayList<>();
        try {
            long engine = ensureEngine();
            String req = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"mesh.nearby_discover\",\"params\":{\"actor_kind\":\"human\",\"actor_id\":\"android-ui\",\"trust\":\"trusted_user\",\"timeout_ms\":" + timeoutMs + "}}";
            String resp = FlxFfiBridge.handleRpcOrFallback(engine, req, null, "rule", "auto:fastest");
            Map<String, Object> root = FlxJsonLite.parseJsonObject(resp);
            if (root == null) return out;
            Object factsObj = root.get("facts");
            if (!(factsObj instanceof Map<?, ?>)) return out;
            Object listObj = ((Map<?, ?>) factsObj).get("devices");
            if (!(listObj instanceof List<?>)) return out;
            for (Object item : (List<?>) listObj) {
                if (!(item instanceof Map<?, ?>)) continue;
                Map<?, ?> m = (Map<?, ?>) item;
                String nodeId = str(m.get("node_id"), "");
                String name = str(m.get("display_name"), "flx Device");
                String os = str(m.get("os_kind"), "unknown");
                String pubHex = str(m.get("pubkey_hex"), "");
                String fp = str(m.get("pubkey_fingerprint"), "");
                String ip = str(m.get("lan_ip"), "");
                int port = intVal(m.get("port"), 41642);
                boolean trusted = Boolean.TRUE.equals(m.get("trusted"));
                String src = str(m.get("source"), "lan_udp");
                String sas = str(m.get("sas_code"), "");
                if (sas.isEmpty() && !pubHex.isEmpty()) sas = deriveSasCode(pubHex);
                out.add(new NearbyDevice(nodeId, name, os, pubHex, fp, ip, port, trusted, src, sas));
            }
        } catch (Throwable ignored) { }
        return out;
    }

    public static String deriveSasCode(String peerPubkeyHex) {
        if (peerPubkeyHex == null || peerPubkeyHex.trim().isEmpty()) return "482 917";
        try {
            long engine = ensureEngine();
            if (engine != 0L) {
                String req = "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"mesh.sas_code\",\"params\":{\"actor_kind\":\"human\",\"actor_id\":\"android-ui\",\"trust\":\"trusted_user\",\"peer_pubkey_hex\":\"" + FlxJsonLite.escapeJsonString(peerPubkeyHex.trim()) + "\"}}";
                String resp = FlxFfiBridge.handleRpcOrFallback(engine, req, null, "rule", "auto:fastest");
                Map<String, Object> root = FlxJsonLite.parseJsonObject(resp);
                if (root != null && root.get("facts") instanceof Map<?, ?>) {
                    String sas = str(((Map<?, ?>) root.get("facts")).get("sas_code"), "");
                    if (!sas.isEmpty()) return sas;
                }
            }
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            byte[] h = md.digest(peerPubkeyHex.trim().toLowerCase(Locale.US).getBytes(StandardCharsets.UTF_8));
            int n = ((h[0] & 0x7F) << 24 | (h[1] & 0xFF) << 16 | (h[2] & 0xFF) << 8 | (h[3] & 0xFF)) % 1000000;
            return String.format(Locale.US, "%03d %03d", n / 1000, n % 1000);
        } catch (Throwable ignored) {
            return "482 917";
        }
    }

    public static PairInputMatch detectPairInput(String raw) {
        String s = raw == null ? "" : raw.trim();
        if (s.isEmpty()) return new PairInputMatch("none", "", "");
        String low = s.toLowerCase(Locale.US);
        if (low.startsWith("flx://") || low.contains("flx://pair"))
            return new PairInputMatch("link", "flx \u914D\u5BF9\u94FE\u63A5", "flx Pair Link");
        if (SHORT_CODE_RE.matcher(s).matches())
            return new PairInputMatch("code", "\u914D\u5BF9\u77ED\u7801", "Pair Short Code");
        if (CIDR_RE.matcher(s).matches())
            return new PairInputMatch("cidr", "\u5C40\u57DF\u7F51\u5B50\u7F51\u6BB5", "LAN Subnet CIDR");
        if (LAN_IP_RE.matcher(s).matches())
            return new PairInputMatch("lan_ip", "\u5C40\u57DF\u7F51\u5730\u5740", "LAN Address");
        return new PairInputMatch("raw", "\u914D\u5BF9\u51ED\u8BC1", "Pair Token");
    }

    public static List<HelpCategory> buildHelpCategories(String pairUri, String shortCode) {
        String code = (shortCode == null || shortCode.trim().isEmpty()) ? "FLX-A4F9-C2E1" : shortCode.trim();
        String uri = (pairUri == null || pairUri.trim().isEmpty()) ? ("flx://pair?code=" + code) : pairUri.trim();
        List<HelpCategory> list = new ArrayList<>();
        list.add(new HelpCategory("desktop", "\u7535\u8111", "Desktop",
            "macOS / Windows / Linux / \u9E3F\u8499 PC", "macOS / Windows / Linux / HarmonyOS PC",
            new String[]{"\u5728\u76EE\u6807\u7535\u8111\u6253\u5F00 flx\uFF0C\u8FDB\u5165\u300C\u7EC4\u7F51\u300D\u70B9\u51FB\u300C+ \u6DFB\u52A0\u8BBE\u5907\u300D\u3002",
                "\u626B\u63CF\u4E8C\u7EF4\u7801\uFF0C\u6216\u7C98\u8D34\u914D\u5BF9\u94FE\u63A5 / \u914D\u5BF9\u77ED\u7801\u3002",
                "\u6838\u5BF9\u53CC\u65B9\u5C4F\u5E55\u7684 6 \u4F4D\u5B89\u5168\u6838\u5BF9\u7801\u4E00\u81F4\u540E\u70B9\u51FB\u540C\u610F\u5373\u53EF\u76F4\u8FDE\u3002"},
            new String[]{"Open flx on the computer and click + Add Device in Mesh.",
                "Scan the QR code or paste the pair link / pair short code.",
                "Confirm the matching 6-digit security code on both screens."}, null, null));
        list.add(new HelpCategory("mobile", "\u624B\u673A\u4E0E\u5E73\u677F", "Phone & Tablet",
            "iOS / Android / \u9E3F\u8499", "iOS / Android / HarmonyOS",
            new String[]{"\u5728\u624B\u673A\u6253\u5F00 flx\uFF0C\u70B9\u51FB\u300C+ \u6DFB\u52A0\u8BBE\u5907\u300D\u5E76\u4F7F\u7528\u626B\u7801\u6216\u76F8\u518C\u8BC6\u56FE\u3002",
                "\u540C\u4E00 Wi-Fi \u4E0B\u4E5F\u53EF\u76F4\u63A5\u5728\u5E95\u90E8\u300C\u9644\u8FD1\u7684\u8BBE\u5907\u300D\u4E00\u952E\u8FDE\u63A5\u3002"},
            new String[]{"Open flx mobile, tap + Add Device -> Scan or pick a QR image.",
                "On the same Wi-Fi, connect directly from Nearby Devices below."}, null, null));
        list.add(new HelpCategory("server", "Linux \u670D\u52A1\u5668 / Docker", "Linux Server / Docker",
            "Linux \u547D\u4EE4\u884C | Docker \u81EA\u52A8\u643A\u5E26\u5F53\u524D\u4EE4\u724C", "Linux CLI | Docker with current LAN token",
            new String[]{"\u5728\u670D\u52A1\u5668\u8FD0\u884C\u4E0B\u65B9\u547D\u4EE4\u884C\u6216 Docker \u5BB9\u5668\u547D\u4EE4\u5373\u53EF\u81EA\u52A8\u52A0\u5165\u5F53\u524D\u5C40\u57DF\u7F51\u3002"},
            new String[]{"Run the Linux CLI or Docker command below on your server to join this LAN."},
            "curl -fsSL https://get.flx.network/install.sh | sh && flx mesh join \"" + uri + "\"",
            "docker run -d --name flx --restart unless-stopped --net=host --cap-add=NET_ADMIN ghcr.io/zhpigh/flx:latest mesh join \"" + uri + "\""));
        list.add(new HelpCategory("lan_devices", "\u514D\u88C5 flx \u8BBF\u95EE\u5185\u7F51\u8BBE\u5907", "LAN Devices (No App)",
            "NAS / \u6253\u5370\u673A / \u6444\u50CF\u5934 \u2014 \u5B50\u7F51\u8DEF\u7531\u5F15\u5BFC", "NAS / Printers / Cameras via subnet routing",
            new String[]{"\u5728\u5185\u7F51\u4EFB\u610F\u4E00\u53F0\u5E38\u5728\u7EBF\u7535\u8111\u6216\u670D\u52A1\u5668\u4E0A\u5F00\u542F\u300C\u5171\u4EAB\u672C\u5730\u5B50\u7F51\u300D\u3002",
                "\u586B\u5165\u5185\u7F51\u7F51\u6BB5\uFF08\u5982 192.168.1.0/24\uFF09\uFF0C\u5176\u4F59\u8BBE\u5907\u5373\u53EF\u514D\u88C5\u8F6F\u4EF6\u76F4\u8FDE NAS/\u6253\u5370\u673A\u3002"},
            new String[]{"Enable Share Local Subnet on an always-on host inside your LAN.",
                "Advertise your LAN CIDR (e.g. 192.168.1.0/24) to reach NAS, printers, and cameras."}, null, null));
        list.add(new HelpCategory("router", "\u8DEF\u7531\u5668", "Router",
            "OpenWrt / \u8F6F\u8DEF\u7531\u7F51\u5173\u4E00\u952E\u547D\u4EE4\u4E0E\u5B50\u7F51\u5E7F\u64AD", "OpenWrt / soft-router gateway & subnet broadcast",
            new String[]{"SSH \u767B\u5F55 OpenWrt / \u8F6F\u8DEF\u7531\u540E\u8FD0\u884C\u4E0B\u65B9\u547D\u4EE4\uFF0C\u5373\u53EF\u5C06\u6574\u7F51\u5E7F\u64AD\u7ED9\u7EC4\u7F51\u8BBE\u5907\u3002"},
            new String[]{"SSH into OpenWrt / soft-router and run the command below to advertise your LAN subnet."},
            "opkg update && opkg install flx && flx mesh join \"" + uri + "\" --advertise-routes=192.168.1.0/24", null));
        return list;
    }

    private static String str(Object o, String def) { return o == null ? def : String.valueOf(o); }

    private static int intVal(Object o, int def) {
        if (o instanceof Number) return ((Number) o).intValue();
        try { return Integer.parseInt(String.valueOf(o)); } catch (Throwable ignored) { return def; }
    }
}
