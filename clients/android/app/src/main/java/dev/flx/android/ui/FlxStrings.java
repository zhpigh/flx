// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Dynamic-pack-backed UI string catalog exposing all 30 options (`system` + 29 languages)
 * aligned 1:1 with `flx-design.html` (`FLX_LANG_OPTS`). Built-in APK tables contain strictly
 * `zh-CN` and `en`; the other 27 languages load dynamically on demand with silent English fallback.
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
    public boolean isZh() { return lang != null && lang.startsWith("zh"); }
    public String localized(String zhText, String enText) { return (lang != null && lang.startsWith("zh")) ? zhText : enText; }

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
        String norm = normalizePreferenceCode(loc.toLanguageTag());
        if (!"system".equals(norm)) return norm;
        String l = loc.getLanguage().toLowerCase(Locale.US);
        String c = loc.getCountry().toUpperCase(Locale.US);
        if (l.startsWith("zh")) return ("TW".equals(c) || "HK".equals(c) || "MO".equals(c)) ? "zh-TW" : "zh-CN";
        return normalizeConcreteCode(l);
    }

    public static String resolveConcreteCode(String preference) {
        String pref = normalizePreferenceCode(preference);
        return "system".equals(pref) ? detectSystemConcreteCode() : pref;
    }

    public static FlxStrings resolve(String preference) {
        String code = resolveConcreteCode(preference);
        if ("zh-CN".equals(code)) return new FlxStrings("zh-CN", false, ZH);
        if ("en".equals(code)) return new FlxStrings("en", false, EN);
        boolean rtlCode = "ar".equals(code) || "fa".equals(code) || "he".equals(code);
        FlxStringsExtra.DynamicPack dyn = FlxStringsExtra.getCachedPack(code);
        if (dyn != null) return new FlxStrings(dyn.code, dyn.rtl || rtlCode, dyn.table);
        return new FlxStrings(code, rtlCode, EN);
    }

    static final Map<String, String> EN = new HashMap<>();
    static final Map<String, String> ZH = new HashMap<>();

    static {
        FlxStringsEn.initEn(EN);
        FlxStringsWave2b.initEn(EN);
        FlxStringsWave2bExtra.initEn(EN);
        FlxStringsZh.initZh(ZH);
        FlxStringsWave2b.initZh(ZH);
        FlxStringsWave2bExtra.initZh(ZH);
    }
}
