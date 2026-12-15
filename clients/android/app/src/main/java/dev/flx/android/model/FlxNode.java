// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URI;
import java.net.URL;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Base64;
import java.util.List;
import java.util.Locale;
import org.json.JSONObject;

/**
 * Outbound node model, share URI / subscription parser, and live TCP latency prober.
 */
public final class FlxNode {
    public final String id;
    public final String name;
    public final String protocol;
    public final String server;
    public final int port;
    public final String iso;
    public final String group;
    public final String rawUri;
    public int rttMs;

    public FlxNode(
        String id,
        String name,
        String protocol,
        String server,
        int port,
        String iso,
        String group,
        String rawUri,
        int rttMs
    ) {
        this.id = id;
        this.name = name;
        this.protocol = protocol;
        this.server = server;
        this.port = port;
        this.iso = iso;
        this.group = group;
        this.rawUri = rawUri;
        this.rttMs = rttMs;
    }

    public JSONObject toJson() {
        JSONObject obj = new JSONObject();
        try {
            obj.put("id", id);
            obj.put("name", name);
            obj.put("protocol", protocol);
            obj.put("server", server);
            obj.put("port", port);
            obj.put("iso", iso);
            obj.put("group", group);
            obj.put("rawUri", rawUri);
            obj.put("rttMs", rttMs);
        } catch (Exception ignored) {
            // Standard JSONObject keys never fail.
        }
        return obj;
    }

    public static FlxNode fromJson(JSONObject obj) {
        return new FlxNode(
            obj.optString("id", "node"),
            obj.optString("name", "Node"),
            obj.optString("protocol", "vless"),
            obj.optString("server", "127.0.0.1"),
            obj.optInt("port", 443),
            obj.optString("iso", "UN"),
            obj.optString("group", "Manual"),
            obj.optString("rawUri", ""),
            obj.optInt("rttMs", -1)
        );
    }

    public static int measureTcpRttMs(String host, int port, int timeoutMs) {
        if (host == null || host.isEmpty() || port <= 0) {
            return -1;
        }
        long start = System.nanoTime();
        try (Socket socket = new Socket()) {
            socket.connect(new InetSocketAddress(host, port), timeoutMs);
            long elapsedMs = (System.nanoTime() - start) / 1_000_000L;
            return (int) Math.max(1L, elapsedMs);
        } catch (Exception e) {
            return -1;
        }
    }

    public static List<FlxNode> fetchSubscription(String subUrl, String groupName) throws Exception {
        URL url = new URL(subUrl);
        HttpURLConnection conn = (HttpURLConnection) url.openConnection();
        conn.setConnectTimeout(8000);
        conn.setReadTimeout(10000);
        conn.setRequestProperty("User-Agent", "flx-android/0.1.0");
        int code = conn.getResponseCode();
        if (code < 200 || code >= 300) {
            throw new IllegalStateException("HTTP " + code);
        }
        StringBuilder sb = new StringBuilder();
        try (BufferedReader br = new BufferedReader(
            new InputStreamReader(conn.getInputStream(), StandardCharsets.UTF_8)
        )) {
            String line;
            while ((line = br.readLine()) != null) {
                sb.append(line).append('\n');
            }
        } finally {
            conn.disconnect();
        }
        String group = (groupName == null || groupName.trim().isEmpty()) ? url.getHost() : groupName.trim();
        return parseNodesPayload(sb.toString(), group);
    }

    public static List<FlxNode> parseNodesPayload(String payload, String group) {
        String trimmed = payload == null ? "" : payload.trim();
        if (trimmed.isEmpty()) {
            return new ArrayList<>();
        }
        String decoded = tryDecodeBase64List(trimmed);
        List<FlxNode> out = new ArrayList<>();
        int idx = 0;
        for (String rawLine : decoded.split("\\r?\\n")) {
            String line = rawLine.trim();
            if (line.isEmpty() || line.startsWith("#")) {
                continue;
            }
            FlxNode parsed = parseSingleUri(line, group, ++idx);
            if (parsed != null) {
                out.add(parsed);
            }
        }
        return out;
    }

    private static String tryDecodeBase64List(String text) {
        if (text.contains("://")) {
            return text;
        }
        try {
            String compact = text.replaceAll("\\s+", "");
            byte[] raw = Base64.getMimeDecoder().decode(compact);
            String s = new String(raw, StandardCharsets.UTF_8);
            if (s.contains("://")) {
                return s;
            }
        } catch (Exception ignored) {
            // Keep original text when not base64.
        }
        return text;
    }

    public static FlxNode parseSingleUri(String uri, String group, int seq) {
        int sep = uri.indexOf("://");
        if (sep <= 0) {
            return null;
        }
        String scheme = uri.substring(0, sep).toLowerCase(Locale.US);
        String proto;
        switch (scheme) {
            case "vless":
            case "trojan":
            case "tuic":
            case "anytls":
            case "ss":
                proto = scheme;
                break;
            case "hysteria2":
            case "hy2":
                proto = "hysteria2";
                break;
            case "wg":
            case "wireguard":
                proto = "wireguard";
                break;
            case "vmess":
                return parseVmessUri(uri, group, seq);
            default:
                return null;
        }
        try {
            URI parsed = URI.create(uri);
            String host = parsed.getHost();
            int port = parsed.getPort() > 0 ? parsed.getPort() : 443;
            if (host == null || host.isEmpty()) {
                return null;
            }
            String frag = parsed.getRawFragment();
            String name = (frag != null && !frag.isEmpty())
                ? URLDecoder.decode(frag, "UTF-8")
                : (proto.toUpperCase(Locale.US) + "-" + host);
            String iso = inferIso(name + " " + host);
            String id = proto + "-" + host + "-" + port + "-" + seq;
            return new FlxNode(id, name, proto, host, port, iso, group, uri, -1);
        } catch (Exception e) {
            return null;
        }
    }

    private static FlxNode parseVmessUri(String uri, String group, int seq) {
        try {
            String body = uri.substring("vmess://".length()).trim();
            byte[] decoded = Base64.getDecoder().decode(body);
            JSONObject obj = new JSONObject(new String(decoded, StandardCharsets.UTF_8));
            String host = obj.optString("add", "");
            int port = obj.optInt("port", 443);
            if (host.isEmpty()) {
                return null;
            }
            String name = obj.optString("ps", "VMESS-" + host);
            String iso = inferIso(name + " " + host);
            return new FlxNode("vmess-" + host + "-" + port + "-" + seq, name, "vmess", host, port, iso, group, uri, -1);
        } catch (Exception e) {
            return null;
        }
    }

    private static String inferIso(String label) {
        String up = label.toUpperCase(Locale.US);
        if (up.contains("TOKYO") || up.contains("OSAKA") || up.contains("JP") || up.contains("日本")) return "JP";
        if (up.contains("SINGAPORE") || up.contains("SG") || up.contains("新加坡")) return "SG";
        if (up.contains("HONG") || up.contains("HK") || up.contains("香港")) return "HK";
        if (up.contains("TAIWAN") || up.contains("TW") || up.contains("台湾")) return "TW";
        if (up.contains("US") || up.contains("SAN JOSE") || up.contains("LOS ANGELES") || up.contains("美国")) return "US";
        if (up.contains("DE") || up.contains("FRANKFURT") || up.contains("德国")) return "DE";
        if (up.contains("UK") || up.contains("LONDON") || up.contains("英国")) return "GB";
        if (up.contains("KR") || up.contains("SEOUL") || up.contains("韩国")) return "KR";
        return "GL";
    }
}
