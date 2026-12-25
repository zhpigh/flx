// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace Flx.Windows.Shell
{
    public sealed record FlxDynamicLanguagePack(
        string Code,
        bool IsRtl,
        string SystemLabel,
        string ThemeSystem,
        string ThemeLight,
        string ThemeDark,
        string ThemeTooltipFmt,
        IReadOnlyDictionary<string, string> V1
    );

    /// <summary>
    /// 30-option (`system` + 29 languages) dynamic language pack loader for Windows.
    /// Built-in compiled tables contain strictly `zh-CN` and `en`; other 27 packs load dynamically
    /// from `%APPDATA%/flx/i18n/&lt;lang&gt;.json` or remote mirror with 100% silent English fallback.
    /// </summary>
    public static class FlxDynamicI18n
    {
        public static readonly IReadOnlyList<string> StandardCodes = new[]
        {
            "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt",
            "it", "nl", "ru", "uk", "pl", "tr", "ar", "fa", "he", "hi",
            "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el"
        };

        public static readonly IReadOnlyList<string> DefaultBaseUrls = new[]
        {
            "https://raw.githubusercontent.com/zhpigh/flx/master/design/i18n/packs",
            "https://cdn.jsdelivr.net/gh/zhpigh/flx@master/design/i18n/packs"
        };

        private static readonly string[] NonZhPrefixes =
        {
            "en", "ja", "ko", "fr", "de", "es", "pt", "it", "nl", "ru", "uk", "pl", "tr",
            "ar", "fa", "he", "hi", "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el"
        };

        private static readonly ConcurrentDictionary<string, FlxDynamicLanguagePack> Cache = new(StringComparer.Ordinal);
        private static readonly HttpClient SharedHttp = new() { Timeout = TimeSpan.FromSeconds(8) };
        private static volatile string? _loadingLanguageCode;

        public static string? LoadingLanguageCode => _loadingLanguageCode;
        public static bool IsLoadingLanguagePack => _loadingLanguageCode != null;

        public static string NormalizeStandardCode(string? raw)
        {
            if (string.IsNullOrWhiteSpace(raw)) return "system";
            string norm = raw.Trim().Replace('_', '-').ToLowerInvariant();
            if (norm == "system" || norm == "auto") return "system";
            if (norm.StartsWith("zh-hant", StringComparison.Ordinal) || norm.StartsWith("zh-tw", StringComparison.Ordinal)
                || norm.StartsWith("zh-hk", StringComparison.Ordinal) || norm.StartsWith("zh-mo", StringComparison.Ordinal))
            {
                return "zh-TW";
            }
            if (norm == "zh" || norm.StartsWith("zh-hans", StringComparison.Ordinal)
                || norm.StartsWith("zh-cn", StringComparison.Ordinal) || norm.StartsWith("zh-sg", StringComparison.Ordinal))
            {
                return "zh-CN";
            }
            if (norm == "no" || norm.StartsWith("no-", StringComparison.Ordinal) || norm == "nn" || norm.StartsWith("nn-", StringComparison.Ordinal)) return "nb";
            if (norm == "iw" || norm.StartsWith("iw-", StringComparison.Ordinal)) return "he";
            if (norm == "in" || norm.StartsWith("in-", StringComparison.Ordinal)) return "id";
            foreach (string pfx in NonZhPrefixes)
            {
                if (norm == pfx || norm.StartsWith(pfx + "-", StringComparison.Ordinal)) return pfx;
            }
            return "system";
        }

        public static string NormalizeConcreteCode(string? raw)
        {
            string std = NormalizeStandardCode(raw);
            return std == "system" ? "en" : std;
        }

        public static bool IsBuiltin(string? code)
        {
            string c = NormalizeConcreteCode(code);
            return c == "zh-CN" || c == "en";
        }

        public static string GetCacheDirectory()
        {
            string appData = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
            if (string.IsNullOrEmpty(appData)) appData = Path.GetTempPath();
            return Path.Combine(appData, "flx", "i18n");
        }

        public static FlxDynamicLanguagePack? GetCachedPack(string? rawLocale)
        {
            string canon = NormalizeConcreteCode(rawLocale);
            if (IsBuiltin(canon)) return null;
            if (Cache.TryGetValue(canon, out FlxDynamicLanguagePack? hit)) return hit;
            string path = Path.Combine(GetCacheDirectory(), canon + ".json");
            if (!File.Exists(path)) return null;
            try
            {
                string json = File.ReadAllText(path);
                FlxDynamicLanguagePack? parsed = ParsePackJson(json, canon);
                if (parsed != null) Cache[canon] = parsed;
                return parsed;
            }
            catch
            {
                return null;
            }
        }

        public static async Task<bool> FetchPackAsync(string code, CancellationToken ct = default)
        {
            string canon = NormalizeConcreteCode(code);
            if (IsBuiltin(canon) || GetCachedPack(canon) != null) return true;
            _loadingLanguageCode = canon;
            try
            {
                foreach (string baseUrl in DefaultBaseUrls)
                {
                    if (ct.IsCancellationRequested) return false;
                    try
                    {
                        string url = $"{baseUrl.TrimEnd('/')}/{canon}.json";
                        string json = await SharedHttp.GetStringAsync(url, ct).ConfigureAwait(false);
                        FlxDynamicLanguagePack? parsed = ParsePackJson(json, canon);
                        if (parsed != null)
                        {
                            string dir = GetCacheDirectory();
                            Directory.CreateDirectory(dir);
                            File.WriteAllText(Path.Combine(dir, canon + ".json"), json);
                            Cache[canon] = parsed;
                            return true;
                        }
                    }
                    catch
                    {
                        // 100% silent fallback to next mirror or built-in English.
                    }
                }
                return false;
            }
            finally
            {
                if (_loadingLanguageCode == canon) _loadingLanguageCode = null;
            }
        }

        public static string Translate(string zh, string en, string? locale)
        {
            string canon = NormalizeConcreteCode(locale);
            if (canon == "zh-CN") return zh;
            if (canon != "en")
            {
                FlxDynamicLanguagePack? pack = GetCachedPack(canon);
                if (pack != null && pack.V1.TryGetValue(zh, out string? val) && !string.IsNullOrEmpty(val))
                {
                    return val;
                }
            }
            return en;
        }

        public static FlxDynamicLanguagePack? ParsePackJson(string json, string expectedCode)
        {
            try
            {
                using JsonDocument doc = JsonDocument.Parse(json);
                JsonElement root = doc.RootElement;
                if (!root.TryGetProperty("code", out JsonElement codeEl)) return null;
                if (NormalizeConcreteCode(codeEl.GetString()) != expectedCode) return null;
                var v1 = new Dictionary<string, string>(StringComparer.Ordinal);
                if (root.TryGetProperty("v1", out JsonElement v1El) && v1El.ValueKind == JsonValueKind.Object)
                {
                    foreach (JsonProperty prop in v1El.EnumerateObject())
                    {
                        if (prop.Value.ValueKind == JsonValueKind.String) v1[prop.Name] = prop.Value.GetString() ?? "";
                    }
                }
                if (v1.Count == 0) return null;
                bool rtl = root.TryGetProperty("dir", out JsonElement dEl) && dEl.GetString() == "rtl";
                string sys = root.TryGetProperty("system_label", out JsonElement sEl) ? (sEl.GetString() ?? "System") : "System";
                string tSys = "System", tLight = "Light", tDark = "Dark", tTip = "Theme: {0}";
                if (root.TryGetProperty("theme", out JsonElement tEl) && tEl.ValueKind == JsonValueKind.Object)
                {
                    if (tEl.TryGetProperty("system", out JsonElement a)) tSys = a.GetString() ?? tSys;
                    if (tEl.TryGetProperty("light", out JsonElement b)) tLight = b.GetString() ?? tLight;
                    if (tEl.TryGetProperty("dark", out JsonElement c)) tDark = c.GetString() ?? tDark;
                    if (tEl.TryGetProperty("tooltip", out JsonElement d)) tTip = d.GetString() ?? tTip;
                }
                return new FlxDynamicLanguagePack(expectedCode, rtl, sys, tSys, tLight, tDark, tTip, v1);
            }
            catch
            {
                return null;
            }
        }
    }
}
