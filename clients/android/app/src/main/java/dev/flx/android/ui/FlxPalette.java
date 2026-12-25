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
 * Unified V1 pure-neutral R===G===B mirrored dual-theme palette (`system | light | dark`)
 * aligned byte-for-byte with `design/tokens/tokens.json` and `flx-design.html`.
 */
public final class FlxPalette {
    public static final String[] THEME_IDS = {"system", "light", "dark"};

    public final String themeId;
    public final boolean isLightSurface;
    public final int bgOuter;
    public final int bgCanvas;
    public final int bgSidebar;
    public final int bgSidebarActive;
    public final int bgCard;
    public final int bgSubtle;
    public final int bgExpand;
    public final int bgRaised;
    public final int bgInput;
    public final int bgTrack;
    public final int bgSegActive;
    public final int borderHairline;
    public final int borderStrong;
    public final int textPrimary;
    public final int textSecondary;
    public final int textMuted;
    public final int accent;
    public final int accentSoft;
    public final int accentContrast;
    public final int statusSuccess;
    public final int statusSuccessSoft;
    public final int statusBlue;
    public final int statusBlueSoft;
    public final int statusDanger;
    public final int statusDangerSoft;
    public final int statusAmber;
    public final int statusAmberSoft;

    private FlxPalette(
        String themeId,
        boolean isLightSurface,
        int bgOuter,
        int bgCanvas,
        int bgSidebar,
        int bgSidebarActive,
        int bgCard,
        int bgSubtle,
        int bgExpand,
        int bgRaised,
        int bgInput,
        int bgTrack,
        int bgSegActive,
        int borderHairline,
        int borderStrong,
        int textPrimary,
        int textSecondary,
        int textMuted,
        int accent,
        int accentSoft,
        int accentContrast,
        int statusSuccess,
        int statusSuccessSoft,
        int statusBlue,
        int statusBlueSoft,
        int statusDanger,
        int statusDangerSoft,
        int statusAmber,
        int statusAmberSoft
    ) {
        this.themeId = themeId;
        this.isLightSurface = isLightSurface;
        this.bgOuter = bgOuter;
        this.bgCanvas = bgCanvas;
        this.bgSidebar = bgSidebar;
        this.bgSidebarActive = bgSidebarActive;
        this.bgCard = bgCard;
        this.bgSubtle = bgSubtle;
        this.bgExpand = bgExpand;
        this.bgRaised = bgRaised;
        this.bgInput = bgInput;
        this.bgTrack = bgTrack;
        this.bgSegActive = bgSegActive;
        this.borderHairline = borderHairline;
        this.borderStrong = borderStrong;
        this.textPrimary = textPrimary;
        this.textSecondary = textSecondary;
        this.textMuted = textMuted;
        this.accent = accent;
        this.accentSoft = accentSoft;
        this.accentContrast = accentContrast;
        this.statusSuccess = statusSuccess;
        this.statusSuccessSoft = statusSuccessSoft;
        this.statusBlue = statusBlue;
        this.statusBlueSoft = statusBlueSoft;
        this.statusDanger = statusDanger;
        this.statusDangerSoft = statusDangerSoft;
        this.statusAmber = statusAmber;
        this.statusAmberSoft = statusAmberSoft;
    }

    public static final FlxPalette LIGHT = new FlxPalette(
        "light", true,
        0xFFE2E2E2, 0xFFECECEC, 0xFFF8F8F8, 0xFFE9E9E9,
        0xFFFFFFFF, 0xFFF5F5F5, 0xFFF5F5F5, 0xFFE9E9E9,
        0x0B000000, 0x14000000, 0xFFFFFFFF,
        0x25000000, 0x3D000000,
        0xFF111111, 0xFF474747, 0xFF666666,
        0xFF111111, 0x14000000, 0xFFFFFFFF,
        0xFF157A4B, 0x1F157A4B,
        0xFF0066D6, 0x1C0066D6,
        0xFFC92A2A, 0x1CC92A2A,
        0xFFA85400, 0x1CA85400
    );

    public static final FlxPalette DARK = new FlxPalette(
        "dark", false,
        0xFF080808, 0xFF0A0A0A, 0xFF131313, 0xFF222222,
        0xFF171717, 0xFF111111, 0xFF111111, 0xFF222222,
        0xFF121212, 0xFF131313, 0xFF2C2C2C,
        0x26FFFFFF, 0x40FFFFFF,
        0xFFF5F5F5, 0xFFB2B2B2, 0xFF8C8C8C,
        0xFFF5F5F5, 0x16FFFFFF, 0xFF0B0B0B,
        0xFF3DD68C, 0x243DD68C,
        0xFF52A9FF, 0x2452A9FF,
        0xFFF56565, 0x24F56565,
        0xFFF5B82E, 0x24F5B82E
    );

    public static FlxPalette resolve(String themeId, boolean systemDark) {
        if ("light".equals(themeId)) return LIGHT;
        if ("dark".equals(themeId)) return DARK;
        return systemDark ? DARK : LIGHT;
    }

    public static boolean isSystemDark(Activity activity) {
        int mask = activity.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return mask == Configuration.UI_MODE_NIGHT_YES;
    }

    public int barChrome() {
        return isLightSurface ? bgCard : bgSidebar;
    }

    public static void syncSystemBars(Activity activity, FlxPalette palette) {
        if (activity == null || palette == null) return;
        Window window = activity.getWindow();
        if (window == null) return;
        int chrome = palette.barChrome();
        window.setBackgroundDrawable(new ColorDrawable(palette.bgCanvas));
        window.setStatusBarColor(chrome);
        window.setNavigationBarColor(chrome);
        if (Build.VERSION.SDK_INT >= 29) {
            window.setNavigationBarContrastEnforced(false);
        }
        View decor = window.getDecorView();
        if (decor == null) return;
        if (Build.VERSION.SDK_INT >= 30) {
            final boolean light = palette.isLightSurface;
            Runnable apply = () -> {
                try {
                    WindowInsetsController ctrl = decor.getWindowInsetsController();
                    if (ctrl != null) {
                        int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                        ctrl.setSystemBarsAppearance(light ? mask : 0, mask);
                    }
                } catch (Throwable ignored) { }
            };
            WindowInsetsController immediate = null;
            try { immediate = decor.getWindowInsetsController(); } catch (Throwable ignored) { }
            if (immediate != null) apply.run(); else decor.post(apply);
        } else {
            @SuppressWarnings("deprecation")
            int flags = decor.getSystemUiVisibility();
            if (palette.isLightSurface) flags |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
            else flags &= ~View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
            @SuppressWarnings("deprecation")
            final int updated = flags;
            decor.setSystemUiVisibility(updated);
        }
    }

    public static int withAlpha(int color, int alpha) {
        return Color.argb(alpha, Color.red(color), Color.green(color), Color.blue(color));
    }
}
