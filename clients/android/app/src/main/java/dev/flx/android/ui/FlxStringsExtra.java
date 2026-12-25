// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import dev.flx.android.model.FlxJsonLite;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.atomic.AtomicLong;

/**
 * On-demand dynamic language pack loader & local disk cache for the 27 non-built-in languages.
 * Built-in compiled tables are strictly `zh-CN` (`zh-Hans`) and `en`.
 * Lookup order: (1) memory cache -> (2) `filesDir/i18n/<lang>.json` -> (3) async fetch
 * (primary GitHub Raw -> jsDelivr mirror). Failures are 100% silent and fall back to built-in `en`.
 */
public final class FlxStringsExtra {
    public static final List<String> DEFAULT_BASE_URLS = Collections.unmodifiableList(Arrays.asList(
        "https://raw.githubusercontent.com/zhpigh/flx/master/design/i18n/packs",
        "https://cdn.jsdelivr.net/gh/zhpigh/flx@master/design/i18n/packs"
    ));

    public static final class DynamicPack {
        public final String code;
        public final boolean rtl;
        public final String systemLabel;
        public final Map<String, String> table;

        DynamicPack(String code, boolean rtl, String systemLabel, Map<String, String> table) {
            this.code = code;
            this.rtl = rtl;
            this.systemLabel = systemLabel;
            this.table = table;
        }
    }

    private static final ConcurrentHashMap<String, DynamicPack> CACHE = new ConcurrentHashMap<>();
    private static final AtomicLong GENERATION = new AtomicLong(0);
    private static volatile File cacheDir;
    private static volatile List<String> baseUrls = DEFAULT_BASE_URLS;
    private static volatile int timeoutMs = 8000;
    private static volatile String loadingLanguageCode;

    private FlxStringsExtra() { }

    public static void initCacheDir(File dir) { cacheDir = dir; }
    public static void setBaseUrls(List<String> urls) {
        baseUrls = (urls == null || urls.isEmpty()) ? DEFAULT_BASE_URLS : urls;
    }
    public static void setTimeoutMs(int ms) { timeoutMs = Math.max(200, ms); }

    public static void resetForTests() {
        CACHE.clear();
        GENERATION.incrementAndGet();
        loadingLanguageCode = null;
        cacheDir = null;
        baseUrls = DEFAULT_BASE_URLS;
        timeoutMs = 8000;
    }

    public static String getLoadingLanguageCode() { return loadingLanguageCode; }
    public static boolean isLoadingLanguagePack() { return loadingLanguageCode != null; }

    public static boolean isBuiltin(String code) {
        String c = FlxStrings.normalizeConcreteCode(code);
        return "zh-CN".equals(c) || "en".equals(c);
    }

    public static DynamicPack getCachedPack(String code) {
        String c = FlxStrings.normalizeConcreteCode(code);
        if (isBuiltin(c)) return null;
        DynamicPack hit = CACHE.get(c);
        if (hit != null) return hit;
        return loadFromDiskIfPresent(c);
    }

    public static boolean isPackReady(String code) {
        String c = FlxStrings.normalizeConcreteCode(code);
        return isBuiltin(c) || getCachedPack(c) != null;
    }

    public static DynamicPack loadFromDiskIfPresent(String code) {
        String c = FlxStrings.normalizeConcreteCode(code);
        if (isBuiltin(c)) return null;
        File dir = cacheDir;
        if (dir == null) return null;
        File f = new File(dir, c + ".json");
        if (!f.isFile() || f.length() <= 16 || f.length() > 2 * 1024 * 1024) return null;
        try {
            byte[] raw = readAllBytes(new FileInputStream(f));
            DynamicPack pack = parsePackJson(new String(raw, StandardCharsets.UTF_8), c);
            if (pack != null) CACHE.put(c, pack);
            return pack;
        } catch (Throwable ignored) {
            return null;
        }
    }

    public static boolean fetchPackSync(String code) {
        String c = FlxStrings.normalizeConcreteCode(code);
        if (isBuiltin(c) || getCachedPack(c) != null) return true;
        List<String> urls = baseUrls;
        for (String base : urls) {
            if (base == null || base.isEmpty()) continue;
            String trimmed = base.endsWith("/") ? base.substring(0, base.length() - 1) : base;
            byte[] raw = downloadBytes(trimmed + "/" + c + ".json");
            if (raw == null) continue;
            DynamicPack pack = parsePackJson(new String(raw, StandardCharsets.UTF_8), c);
            if (pack != null) {
                persistAtomically(c, raw);
                CACHE.put(c, pack);
                return true;
            }
        }
        return false;
    }

    /**
     * Ensures the dynamic pack for `preference` is loaded without blocking UI.
     * Returns true if an async download was started (caller should show loading UI).
     */
    public static boolean ensurePackAsync(
        String preference,
        ExecutorService io,
        java.util.function.Consumer<Runnable> postMain,
        Runnable onSettled
    ) {
        String target = FlxStrings.resolveConcreteCode(preference);
        long gen = GENERATION.incrementAndGet();
        if (isPackReady(target)) {
            loadingLanguageCode = null;
            return false;
        }
        loadingLanguageCode = target;
        io.submit(() -> {
            fetchPackSync(target);
            if (GENERATION.get() != gen) return;
            loadingLanguageCode = null;
            if (onSettled != null) postMain.accept(onSettled);
        });
        return true;
    }

    @SuppressWarnings("unchecked")
    public static DynamicPack parsePackJson(String json, String expectedCode) {
        Map<String, Object> root = FlxJsonLite.parseJsonObject(json);
        if (root == null) return null;
        Object codeObj = root.get("code");
        if (!(codeObj instanceof String)) return null;
        if (!expectedCode.equals(FlxStrings.normalizeConcreteCode((String) codeObj))) return null;
        Object androidObj = root.get("android");
        if (!(androidObj instanceof Map)) return null;
        Map<String, Object> rawTable = (Map<String, Object>) androidObj;
        if (rawTable.isEmpty()) return null;
        Map<String, String> table = new HashMap<>(rawTable.size() * 2);
        for (Map.Entry<String, Object> e : rawTable.entrySet()) {
            if (e.getValue() instanceof String) table.put(e.getKey(), (String) e.getValue());
        }
        boolean rtl = "rtl".equals(root.get("dir"));
        String sysLabel = root.get("system_label") instanceof String ? (String) root.get("system_label") : "System";
        return new DynamicPack(expectedCode, rtl, sysLabel, Collections.unmodifiableMap(table));
    }

    private static void persistAtomically(String code, byte[] raw) {
        File dir = cacheDir;
        if (dir == null) return;
        try {
            if (!dir.exists()) dir.mkdirs();
            File tmp = new File(dir, code + ".json.tmp");
            File dst = new File(dir, code + ".json");
            try (FileOutputStream fos = new FileOutputStream(tmp)) { fos.write(raw); }
            if (!tmp.renameTo(dst)) {
                try (FileOutputStream fos = new FileOutputStream(dst)) { fos.write(raw); }
                tmp.delete();
            }
        } catch (Throwable ignored) { }
    }

    private static byte[] downloadBytes(String urlStr) {
        try {
            if (urlStr.startsWith("file:")) {
                File f = new File(new URL(urlStr).toURI());
                if (!f.isFile() || f.length() > 2 * 1024 * 1024) return null;
                return readAllBytes(new FileInputStream(f));
            }
            HttpURLConnection conn = (HttpURLConnection) new URL(urlStr).openConnection();
            conn.setConnectTimeout(timeoutMs);
            conn.setReadTimeout(timeoutMs);
            conn.setUseCaches(false);
            int code = conn.getResponseCode();
            if (code < 200 || code >= 300) return null;
            return readAllBytes(conn.getInputStream());
        } catch (Throwable ignored) {
            return null;
        }
    }

    private static byte[] readAllBytes(InputStream in) throws Exception {
        try (InputStream src = in; ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] buf = new byte[4096];
            int n;
            while ((n = src.read(buf)) >= 0) {
                out.write(buf, 0, n);
                if (out.size() > 2 * 1024 * 1024) return null;
            }
            return out.toByteArray();
        }
    }
}
