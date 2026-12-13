// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Drawing;

namespace Flx.Windows.Shell
{
    public sealed record FlxThemePalette(
        string ThemeId,
        string BgCanvas,
        string BgSidebar,
        string BgSubtle,
        string BgElevated,
        string BgRaised,
        string TextPrimary,
        string TextSecondary,
        string Accent,
        string StatusSuccess,
        string StatusDanger,
        string StatusAmber
    );

    /// <summary>
    /// Six canonical theme palettes aligned byte-for-byte with `design/tokens/tokens.json`
    /// plus synchronous `WebView2.DefaultBackgroundColor` zero-FOUC resolver.
    /// </summary>
    public static class FlxThemeTokens
    {
        public static readonly IReadOnlyList<string> ThemeIds = new[]
        {
            "system",
            "light",
            "dark",
            "midnight",
            "warm-paper",
            "high-contrast"
        };

        public static readonly FlxThemePalette Light = new(
            ThemeId: "light",
            BgCanvas: "#FFFFFF",
            BgSidebar: "#F7F8FA",
            BgSubtle: "#F2F3F5",
            BgElevated: "#FFFFFF",
            BgRaised: "#ECEEF2",
            TextPrimary: "#111316",
            TextSecondary: "#4B515E",
            Accent: "#2F6FEB",
            StatusSuccess: "#15803D",
            StatusDanger: "#C93137",
            StatusAmber: "#B45309"
        );

        public static readonly FlxThemePalette Dark = new(
            ThemeId: "dark",
            BgCanvas: "#111316",
            BgSidebar: "#16181D",
            BgSubtle: "#1C1F26",
            BgElevated: "#1C1F26",
            BgRaised: "#272B35",
            TextPrimary: "#F2F4F8",
            TextSecondary: "#9FA7B5",
            Accent: "#58A6FF",
            StatusSuccess: "#3FB950",
            StatusDanger: "#F87171",
            StatusAmber: "#F59E0B"
        );

        public static readonly FlxThemePalette Midnight = new(
            ThemeId: "midnight",
            BgCanvas: "#000000",
            BgSidebar: "#090B0E",
            BgSubtle: "#12151B",
            BgElevated: "#141820",
            BgRaised: "#1E2430",
            TextPrimary: "#F2F4F8",
            TextSecondary: "#8C93A1",
            Accent: "#58A6FF",
            StatusSuccess: "#3FB950",
            StatusDanger: "#E5484D",
            StatusAmber: "#F59E0B"
        );

        public static readonly FlxThemePalette WarmPaper = new(
            ThemeId: "warm-paper",
            BgCanvas: "#FAF7F2",
            BgSidebar: "#F3EFE6",
            BgSubtle: "#ECE6DA",
            BgElevated: "#FFFFFF",
            BgRaised: "#E5DEC9",
            TextPrimary: "#1E1B18",
            TextSecondary: "#625B53",
            Accent: "#2F6FEB",
            StatusSuccess: "#15803D",
            StatusDanger: "#E5484D",
            StatusAmber: "#D97706"
        );

        public static readonly FlxThemePalette HighContrast = new(
            ThemeId: "high-contrast",
            BgCanvas: "#000000",
            BgSidebar: "#0A0A0A",
            BgSubtle: "#141414",
            BgElevated: "#1A1A1A",
            BgRaised: "#262626",
            TextPrimary: "#FFFFFF",
            TextSecondary: "#E5E7EB",
            Accent: "#79B8FF",
            StatusSuccess: "#56D364",
            StatusDanger: "#FF6B6B",
            StatusAmber: "#FFB84D"
        );

        public static FlxThemePalette Resolve(string themePreference, bool systemIsDark) =>
            themePreference switch
            {
                "light" => Light,
                "dark" => Dark,
                "midnight" => Midnight,
                "warm-paper" => WarmPaper,
                "high-contrast" => HighContrast,
                _ => systemIsDark ? Dark : Light
            };

        /// <summary>
        /// Converts resolved canvas hex to `System.Drawing.Color` for
        /// `ICoreWebView2Controller2.DefaultBackgroundColor` before first paint (0ms FOUC).
        /// </summary>
        public static Color ResolveWebViewDefaultBackground(string themePreference, bool systemIsDark)
        {
            FlxThemePalette palette = Resolve(themePreference, systemIsDark);
            return ColorTranslator.FromHtml(palette.BgCanvas);
        }
    }
}
