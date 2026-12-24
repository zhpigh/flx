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
    }
}
