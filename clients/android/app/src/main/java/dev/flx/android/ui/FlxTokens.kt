// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui

import android.app.Activity
import android.graphics.drawable.ColorDrawable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowInsetsControllerCompat

/** V1 pure-neutral mirrored dual-theme IDs aligned with `design/tokens/tokens.json` and `FlxPalette.java`. */
enum class FlxThemeId(val rawId: String) {
    SYSTEM("system"),
    LIGHT("light"),
    DARK("dark");

    companion object {
        fun fromRaw(raw: String?): FlxThemeId =
            entries.firstOrNull { it.rawId == raw } ?: SYSTEM
    }
}

/** Pure-neutral R===G===B mirrored dual-theme semantic palette (zero shadows, 0.5dp Retina hairline). */
data class FlxColorPalette(
    val themeId: FlxThemeId,
    val isLightSurface: Boolean,
    val bgOuter: Color,
    val bgCanvas: Color,
    val bgSidebar: Color,
    val bgSidebarActive: Color,
    val bgSubtle: Color,
    val bgExpand: Color,
    val bgElevated: Color,
    val bgRaised: Color,
    val bgInput: Color,
    val bgTrack: Color,
    val bgSegActive: Color,
    val borderHairline: Color,
    val borderStrong: Color,
    val textPrimary: Color,
    val textSecondary: Color,
    val textMuted: Color,
    val accent: Color,
    val accentContrast: Color,
    val statusSuccess: Color,
    val statusDanger: Color,
    val statusAmber: Color
)

object FlxTokens {
    val MinTouchTarget = 48.dp
    val HairlineWidth = 0.5.dp
    val CardElevation = 0.dp
    val InputFontSize = 16.sp
    val MobileHeadingSize = 22.sp
    val MobileBodySize = 15.sp
    val TabletSidebarWidth = 156.dp

    val Light = FlxColorPalette(
        themeId = FlxThemeId.LIGHT,
        isLightSurface = true,
        bgOuter = Color(0xFFE2E2E2),
        bgCanvas = Color(0xFFECECEC),
        bgSidebar = Color(0xFFF8F8F8),
        bgSidebarActive = Color(0xFFE9E9E9),
        bgSubtle = Color(0xFFF5F5F5),
        bgExpand = Color(0xFFF5F5F5),
        bgElevated = Color(0xFFFFFFFF),
        bgRaised = Color(0xFFE9E9E9),
        bgInput = Color(0x0B000000),
        bgTrack = Color(0x14000000),
        bgSegActive = Color(0xFFFFFFFF),
        borderHairline = Color(0x25000000),
        borderStrong = Color(0x3D000000),
        textPrimary = Color(0xFF111111),
        textSecondary = Color(0xFF474747),
        textMuted = Color(0xFF666666),
        accent = Color(0xFF111111),
        accentContrast = Color(0xFFFFFFFF),
        statusSuccess = Color(0xFF157A4B),
        statusDanger = Color(0xFFC92A2A),
        statusAmber = Color(0xFFA85400)
    )

    val Dark = FlxColorPalette(
        themeId = FlxThemeId.DARK,
        isLightSurface = false,
        bgOuter = Color(0xFF080808),
        bgCanvas = Color(0xFF0A0A0A),
        bgSidebar = Color(0xFF131313),
        bgSidebarActive = Color(0xFF222222),
        bgSubtle = Color(0xFF111111),
        bgExpand = Color(0xFF111111),
        bgElevated = Color(0xFF171717),
        bgRaised = Color(0xFF222222),
        bgInput = Color(0xFF121212),
        bgTrack = Color(0xFF131313),
        bgSegActive = Color(0xFF2C2C2C),
        borderHairline = Color(0x26FFFFFF),
        borderStrong = Color(0x40FFFFFF),
        textPrimary = Color(0xFFF5F5F5),
        textSecondary = Color(0xFFB2B2B2),
        textMuted = Color(0xFF8C8C8C),
        accent = Color(0xFFF5F5F5),
        accentContrast = Color(0xFF0B0B0B),
        statusSuccess = Color(0xFF3DD68C),
        statusDanger = Color(0xFFF56565),
        statusAmber = Color(0xFFF5B82E)
    )

    fun resolve(preference: FlxThemeId, systemDark: Boolean): FlxColorPalette = when (preference) {
        FlxThemeId.SYSTEM -> if (systemDark) Dark else Light
        FlxThemeId.LIGHT -> Light
        FlxThemeId.DARK -> Dark
    }

    /** Zero-FOUC system bar synchronization executed synchronously inside Activity.onCreate. */
    fun syncSystemBars(activity: Activity, palette: FlxColorPalette) {
        val window = activity.window ?: return
        val canvasArgb = palette.bgCanvas.toArgb()
        val chromeArgb = (if (palette.isLightSurface) palette.bgElevated else palette.bgSidebar).toArgb()
        window.setBackgroundDrawable(ColorDrawable(canvasArgb))
        @Suppress("DEPRECATION")
        window.statusBarColor = chromeArgb
        @Suppress("DEPRECATION")
        window.navigationBarColor = chromeArgb
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        controller.isAppearanceLightStatusBars = palette.isLightSurface
        controller.isAppearanceLightNavigationBars = palette.isLightSurface
    }
}
