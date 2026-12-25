// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Drawing;

namespace Flx.Windows.Shell
{
    public sealed record FlxThemePalette(
        string ThemeId,
        bool IsDark,
        string BgOuter,
        string BgCanvas,
        string BgSidebar,
        string BgSidebarActive,
        string MobileChromeBg,
        string SystemBarBg,
        string BgSubtle,
        string BgExpand,
        string BgElevated,
        string BgRaised,
        string BgInput,
        string BgTrack,
        string BgSegActive,
        string BorderHairline,
        string BorderStrong,
        string TextPrimary,
        string TextSecondary,
        string TextMuted,
        string Accent,
        string AccentContrast,
        string StatusSuccess,
        string StatusDanger,
        string StatusAmber,
        double HairlinePx,
        bool ZeroShadows
    );

    /// <summary>
    /// V1 pure-neutral R===G===B mirrored dual-theme (`system | light | dark`) aligned
    /// byte-for-byte with `design/tokens/tokens.json` plus synchronous zero-FOUC background resolver.
    /// </summary>
    public static class FlxThemeTokens
    {
        public const double RetinaHairlinePx = 0.5;
        public const bool ZeroCardShadows = true;

        public static readonly IReadOnlyList<string> ThemeIds = new[]
        {
            "system",
            "light",
            "dark"
        };

        public static readonly FlxThemePalette Light = new(
            ThemeId: "light",
            IsDark: false,
            BgOuter: "#E2E2E2",
            BgCanvas: "#ECECEC",
            BgSidebar: "#F8F8F8",
            BgSidebarActive: "#E9E9E9",
            MobileChromeBg: "#FFFFFF",
            SystemBarBg: "#FFFFFF",
            BgSubtle: "#F5F5F5",
            BgExpand: "#F5F5F5",
            BgElevated: "#FFFFFF",
            BgRaised: "#E9E9E9",
            BgInput: "rgba(0, 0, 0, 0.045)",
            BgTrack: "rgba(0, 0, 0, 0.08)",
            BgSegActive: "#FFFFFF",
            BorderHairline: "rgba(0, 0, 0, 0.145)",
            BorderStrong: "rgba(0, 0, 0, 0.24)",
            TextPrimary: "#111111",
            TextSecondary: "#474747",
            TextMuted: "#666666",
            Accent: "#111111",
            AccentContrast: "#FFFFFF",
            StatusSuccess: "#157A4B",
            StatusDanger: "#C92A2A",
            StatusAmber: "#A85400",
            HairlinePx: RetinaHairlinePx,
            ZeroShadows: ZeroCardShadows
        );

        public static readonly FlxThemePalette Dark = new(
            ThemeId: "dark",
            IsDark: true,
            BgOuter: "#080808",
            BgCanvas: "#0A0A0A",
            BgSidebar: "#131313",
            BgSidebarActive: "#222222",
            MobileChromeBg: "#131313",
            SystemBarBg: "#131313",
            BgSubtle: "#111111",
            BgExpand: "#111111",
            BgElevated: "#171717",
            BgRaised: "#222222",
            BgInput: "#121212",
            BgTrack: "#131313",
            BgSegActive: "#2C2C2C",
            BorderHairline: "rgba(255, 255, 255, 0.15)",
            BorderStrong: "rgba(255, 255, 255, 0.25)",
            TextPrimary: "#F5F5F5",
            TextSecondary: "#B2B2B2",
            TextMuted: "#8C8C8C",
            Accent: "#F5F5F5",
            AccentContrast: "#0B0B0B",
            StatusSuccess: "#3DD68C",
            StatusDanger: "#F56565",
            StatusAmber: "#F5B82E",
            HairlinePx: RetinaHairlinePx,
            ZeroShadows: ZeroCardShadows
        );

        public static FlxThemePalette Resolve(string themePreference, bool systemIsDark) =>
            themePreference switch
            {
                "light" => Light,
                "dark" => Dark,
                _ => systemIsDark ? Dark : Light
            };

        public static Color ResolveWebViewDefaultBackground(string themePreference, bool systemIsDark)
        {
            FlxThemePalette palette = Resolve(themePreference, systemIsDark);
            return ColorTranslator.FromHtml(palette.BgCanvas);
        }

        /// <summary>Localized theme label (`系统 / 浅色 / 深色` in zh-Hans, `System / Light / Dark` in en, etc.).</summary>
        public static string GetThemeLabel(string themeId, string locale = "en")
        {
            string norm = (locale ?? "en").Replace('_', '-').ToLowerInvariant();
            if (norm.StartsWith("zh-hant", StringComparison.Ordinal) || norm.StartsWith("zh-tw", StringComparison.Ordinal) || norm.StartsWith("zh-hk", StringComparison.Ordinal))
            {
                return themeId switch { "light" => "淺色", "dark" => "深色", _ => "系統" };
            }
            if (norm.StartsWith("zh", StringComparison.Ordinal))
            {
                return themeId switch { "light" => "浅色", "dark" => "深色", _ => "系统" };
            }
            if (norm.StartsWith("ja", StringComparison.Ordinal))
            {
                return themeId switch { "light" => "ライト", "dark" => "ダーク", _ => "システム" };
            }
            if (norm.StartsWith("ko", StringComparison.Ordinal))
            {
                return themeId switch { "light" => "라이트", "dark" => "다크", _ => "시스템" };
            }
            if (norm.StartsWith("ar", StringComparison.Ordinal))
            {
                return themeId switch { "light" => "فاتح", "dark" => "داكن", _ => "النظام" };
            }
            return themeId switch { "light" => "Light", "dark" => "Dark", _ => "System" };
        }

        /// <summary>Localized tooltip with localized prefix (zero Chinese leak in non-Chinese locales).</summary>
        public static string GetThemeTooltip(string themeId, string locale = "en")
        {
            string norm = (locale ?? "en").Replace('_', '-').ToLowerInvariant();
            string label = GetThemeLabel(themeId, locale);
            if (norm.StartsWith("zh-hant", StringComparison.Ordinal) || norm.StartsWith("zh-tw", StringComparison.Ordinal) || norm.StartsWith("zh-hk", StringComparison.Ordinal))
            {
                return $"主題：{label}";
            }
            if (norm.StartsWith("zh", StringComparison.Ordinal)) return $"主题：{label}";
            if (norm.StartsWith("ja", StringComparison.Ordinal)) return $"テーマ：{label}";
            if (norm.StartsWith("ko", StringComparison.Ordinal)) return $"테마: {label}";
            if (norm.StartsWith("ar", StringComparison.Ordinal)) return $"المظهر: {label}";
            return $"Theme: {label}";
        }

        public static string GetThemeLabelZh(string themeId) => GetThemeLabel(themeId, "zh-Hans");
        public static string GetThemeTooltipZh(string themeId) => GetThemeTooltip(themeId, "zh-Hans");

        public static string GetNextThemeId(string themeId) =>
            themeId switch
            {
                "system" => "light",
                "light" => "dark",
                _ => "system"
            };

        public static string GetThemeIconKey(string themeId) =>
            themeId switch
            {
                "light" => "sun",
                "dark" => "moon",
                _ => "monitor"
            };

        public static FlxSidebarThemeSwitcherModel BuildSidebarThemeSwitcher(string themeId, bool isCollapsed, string locale = "en")
        {
            string active = themeId is "light" or "dark" ? themeId : "system";
            var items = new[]
            {
                new FlxSidebarThemeOption("system", "monitor", GetThemeLabel("system", locale), GetThemeTooltip("system", locale), active == "system"),
                new FlxSidebarThemeOption("light", "sun", GetThemeLabel("light", locale), GetThemeTooltip("light", locale), active == "light"),
                new FlxSidebarThemeOption("dark", "moon", GetThemeLabel("dark", locale), GetThemeTooltip("dark", locale), active == "dark")
            };
            return new FlxSidebarThemeSwitcherModel(
                ActiveThemeId: active,
                ActiveTooltip: GetThemeTooltip(active, locale),
                NextThemeId: GetNextThemeId(active),
                IsCollapsed: isCollapsed,
                Mode: isCollapsed ? "cycle_icon" : "segmented_3",
                HasDividerAbove: false,
                Options: items
            );
        }
    }

    public sealed record FlxSidebarThemeOption(
        string ThemeId,
        string IconKey,
        string Label,
        string Tooltip,
        bool IsSelected
    );

    public sealed record FlxSidebarThemeSwitcherModel(
        string ActiveThemeId,
        string ActiveTooltip,
        string NextThemeId,
        bool IsCollapsed,
        string Mode,
        bool HasDividerAbove,
        IReadOnlyList<FlxSidebarThemeOption> Options
    );
}
