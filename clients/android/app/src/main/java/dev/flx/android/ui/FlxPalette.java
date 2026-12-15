// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.app.Activity;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.os.Build;
import android.view.View;
import android.view.Window;
import android.view.WindowInsetsController;

/**
 * Lux minimalist palette with pure white / dark adaptive canvas and singular emerald accent.
 * Supports all 6 canonical theme IDs (`system`, `light`, `dark`, `midnight`, `warm-paper`, `high-contrast`).
 */
public final class FlxPalette {
    public final String themeId;
    public final boolean isLightSurface;
    public final int bgCanvas;
    public final int bgCard;
    public final int bgSubtle;
    public final int bgRaised;
    public final int borderHairline;
    public final int textPrimary;
    public final int textSecondary;
    public final int accent;
    public final int accentSoft;
    public final int accentContrast;
    public final int statusDanger;
    public final int statusAmber;

    private FlxPalette(
        String themeId,
        boolean isLightSurface,
        int bgCanvas,
        int bgCard,
        int bgSubtle,
        int bgRaised,
        int borderHairline,
        int textPrimary,
        int textSecondary,
        int accent,
        int accentSoft,
        int accentContrast,
        int statusDanger,
        int statusAmber
    ) {
        this.themeId = themeId;
        this.isLightSurface = isLightSurface;
        this.bgCanvas = bgCanvas;
        this.bgCard = bgCard;
        this.bgSubtle = bgSubtle;
        this.bgRaised = bgRaised;
        this.borderHairline = borderHairline;
        this.textPrimary = textPrimary;
        this.textSecondary = textSecondary;
        this.accent = accent;
        this.accentSoft = accentSoft;
        this.accentContrast = accentContrast;
        this.statusDanger = statusDanger;
        this.statusAmber = statusAmber;
    }

    public static final FlxPalette LIGHT = new FlxPalette(
        "light", true,
        0xFFFFFFFF, 0xFFFFFFFF, 0xFFF5F6F8, 0xFFEBEEF2, 0x1A111316,
        0xFF111316, 0xFF5A6170,
        0xFF10B981, 0x1A10B981, 0xFFFFFFFF,
        0xFFC93137, 0xFFB45309
    );

    public static final FlxPalette DARK = new FlxPalette(
        "dark", false,
        0xFF111316, 0xFF171A20, 0xFF1E222A, 0xFF282D38, 0x1EFFFFFF,
        0xFFF2F4F8, 0xFF9AA3B2,
        0xFF34D399, 0x2234D399, 0xFF0A1410,
        0xFFF87171, 0xFFF59E0B
    );

    public static final FlxPalette MIDNIGHT = new FlxPalette(
        "midnight", false,
        0xFF000000, 0xFF0C0F14, 0xFF141820, 0xFF1F2530, 0x22FFFFFF,
        0xFFF2F4F8, 0xFF8C93A1,
        0xFF34D399, 0x2234D399, 0xFF07120E,
        0xFFE5484D, 0xFFF59E0B
    );

    public static final FlxPalette WARM_PAPER = new FlxPalette(
        "warm-paper", true,
        0xFFFAF7F2, 0xFFFFFFFF, 0xFFF1ECE2, 0xFFE6DFD1, 0x1F1E1B18,
        0xFF1E1B18, 0xFF625B53,
        0xFF059669, 0x1A059669, 0xFFFFFFFF,
        0xFFE5484D, 0xFFD97706
    );

    public static final FlxPalette HIGH_CONTRAST = new FlxPalette(
        "high-contrast", false,
        0xFF000000, 0xFF0E0E0E, 0xFF191919, 0xFF2A2A2A, 0x66FFFFFF,
        0xFFFFFFFF, 0xFFE5E7EB,
        0xFF34D399, 0x3334D399, 0xFF000000,
        0xFFFF6B6B, 0xFFFFB84D
    );

    public static FlxPalette resolve(String themeId, boolean systemDark) {
        if ("light".equals(themeId)) return LIGHT;
        if ("dark".equals(themeId)) return DARK;
        if ("midnight".equals(themeId)) return MIDNIGHT;
        if ("warm-paper".equals(themeId)) return WARM_PAPER;
        if ("high-contrast".equals(themeId)) return HIGH_CONTRAST;
        return systemDark ? DARK : LIGHT;
    }

    public static boolean isSystemDark(Activity activity) {
        int mask = activity.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return mask == Configuration.UI_MODE_NIGHT_YES;
    }

    public static void syncSystemBars(Activity activity, FlxPalette palette) {
        Window window = activity.getWindow();
        if (window == null) {
            return;
        }
        window.setBackgroundDrawable(new ColorDrawable(palette.bgCanvas));
        window.setStatusBarColor(palette.bgCanvas);
        window.setNavigationBarColor(palette.bgCanvas);
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController ctrl = window.getInsetsController();
            if (ctrl != null) {
                int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                ctrl.setSystemBarsAppearance(palette.isLightSurface ? mask : 0, mask);
            }
        } else {
            View decor = window.getDecorView();
            int flags = decor.getSystemUiVisibility();
            if (palette.isLightSurface) {
                flags |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
            } else {
                flags &= ~View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
            }
            decor.setSystemUiVisibility(flags);
        }
    }

    public static int withAlpha(int color, int alpha) {
        return Color.argb(alpha, Color.red(color), Color.green(color), Color.blue(color));
    }
}
