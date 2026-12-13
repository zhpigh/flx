// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui

import android.app.Activity
import android.graphics.drawable.ColorDrawable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowInsetsControllerCompat

/** Six canonical theme IDs matching cross-platform flx token contract. */
enum class FlxThemeId(val rawId: String) {
    SYSTEM("system"),
    LIGHT("light"),
    DARK("dark"),
    MIDNIGHT("midnight"),
    WARM_PAPER("warm-paper"),
    HIGH_CONTRAST("high-contrast");

    companion object {
        fun fromRaw(raw: String?): FlxThemeId =
            entries.firstOrNull { it.rawId == raw } ?: SYSTEM
    }
}

/** Material3-free minimalist semantic palette aligned byte-for-byte with `design/tokens/tokens.json`. */
data class FlxColorPalette(
    val themeId: FlxThemeId,
    val isLightSurface: Boolean,
    val bgCanvas: Color,
    val bgSidebar: Color,
    val bgSubtle: Color,
    val bgElevated: Color,
    val bgRaised: Color,
    val borderHairline: Color,
    val textPrimary: Color,
    val textSecondary: Color,
    val accent: Color,
    val accentContrast: Color,
    val statusSuccess: Color,
    val statusDanger: Color,
    val statusAmber: Color
)

object FlxTokens {
    val MinTouchTarget = 48.dp
    val InputFontSize = 16.sp
    val MobileHeadingSize = 28.sp
    val MobileBodySize = 15.sp
    val TvOverscanBlock = 54.dp
    val TvOverscanInline = 96.dp
    val TvFocusRingWidth = 3.dp
    val TvBodySize = 24.sp
    val TvHeadingSize = 38.sp

    val Light = FlxColorPalette(
        themeId = FlxThemeId.LIGHT,
        isLightSurface = true,
        bgCanvas = Color(0xFFFFFFFF),
        bgSidebar = Color(0xFFF7F8FA),
        bgSubtle = Color(0xFFF2F3F5),
        bgElevated = Color(0xFFFFFFFF),
        bgRaised = Color(0xFFECEEF2),
        borderHairline = Color(0x12000000),
        textPrimary = Color(0xFF111316),
        textSecondary = Color(0xFF5E6470),
        accent = Color(0xFF2F6FEB),
        accentContrast = Color(0xFFFFFFFF),
        statusSuccess = Color(0xFF15803D),
        statusDanger = Color(0xFFE5484D),
        statusAmber = Color(0xFFD97706)
    )

    val Dark = FlxColorPalette(
        themeId = FlxThemeId.DARK,
        isLightSurface = false,
        bgCanvas = Color(0xFF111316),
        bgSidebar = Color(0xFF16181D),
        bgSubtle = Color(0xFF1C1F26),
        bgElevated = Color(0xFF1C1F26),
        bgRaised = Color(0xFF272B35),
        borderHairline = Color(0x14FFFFFF),
        textPrimary = Color(0xFFF2F4F8),
        textSecondary = Color(0xFF8C93A1),
        accent = Color(0xFF58A6FF),
        accentContrast = Color(0xFF0C1118),
        statusSuccess = Color(0xFF3FB950),
        statusDanger = Color(0xFFE5484D),
        statusAmber = Color(0xFFF59E0B)
    )

    val Midnight = FlxColorPalette(
        themeId = FlxThemeId.MIDNIGHT,
        isLightSurface = false,
        bgCanvas = Color(0xFF000000),
        bgSidebar = Color(0xFF090B0E),
        bgSubtle = Color(0xFF12151B),
        bgElevated = Color(0xFF141820),
        bgRaised = Color(0xFF1E2430),
        borderHairline = Color(0x14FFFFFF),
        textPrimary = Color(0xFFF2F4F8),
        textSecondary = Color(0xFF8C93A1),
        accent = Color(0xFF58A6FF),
        accentContrast = Color(0xFF0C1118),
        statusSuccess = Color(0xFF3FB950),
        statusDanger = Color(0xFFE5484D),
        statusAmber = Color(0xFFF59E0B)
    )

    val WarmPaper = FlxColorPalette(
        themeId = FlxThemeId.WARM_PAPER,
        isLightSurface = true,
        bgCanvas = Color(0xFFFAF7F2),
        bgSidebar = Color(0xFFF3EFE6),
        bgSubtle = Color(0xFFECE6DA),
        bgElevated = Color(0xFFFFFFFF),
        bgRaised = Color(0xFFE5DEC9),
        borderHairline = Color(0x171E1B18),
        textPrimary = Color(0xFF1E1B18),
        textSecondary = Color(0xFF625B53),
        accent = Color(0xFF2F6FEB),
        accentContrast = Color(0xFFFFFFFF),
        statusSuccess = Color(0xFF15803D),
        statusDanger = Color(0xFFE5484D),
        statusAmber = Color(0xFFD97706)
    )

    val HighContrast = FlxColorPalette(
        themeId = FlxThemeId.HIGH_CONTRAST,
        isLightSurface = false,
        bgCanvas = Color(0xFF000000),
        bgSidebar = Color(0xFF0A0A0A),
        bgSubtle = Color(0xFF141414),
        bgElevated = Color(0xFF1A1A1A),
        bgRaised = Color(0xFF262626),
        borderHairline = Color(0x4DFFFFFF),
        textPrimary = Color(0xFFFFFFFF),
        textSecondary = Color(0xFFE5E7EB),
        accent = Color(0xFF79B8FF),
        accentContrast = Color(0xFF000000),
        statusSuccess = Color(0xFF56D364),
        statusDanger = Color(0xFFFF6B6B),
        statusAmber = Color(0xFFFFB84D)
    )

    fun resolve(preference: FlxThemeId, systemDark: Boolean): FlxColorPalette = when (preference) {
        FlxThemeId.SYSTEM -> if (systemDark) Dark else Light
        FlxThemeId.LIGHT -> Light
        FlxThemeId.DARK -> Dark
        FlxThemeId.MIDNIGHT -> Midnight
        FlxThemeId.WARM_PAPER -> WarmPaper
        FlxThemeId.HIGH_CONTRAST -> HighContrast
    }

    /** Zero-FOUC system bar synchronization executed synchronously inside Activity.onCreate. */
    fun syncSystemBars(activity: Activity, palette: FlxColorPalette) {
        val window = activity.window ?: return
        val canvasArgb = palette.bgCanvas.toArgb()
        window.setBackgroundDrawable(ColorDrawable(canvasArgb))
        @Suppress("DEPRECATION")
        window.statusBarColor = canvasArgb
        @Suppress("DEPRECATION")
        window.navigationBarColor = canvasArgb
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        controller.isAppearanceLightStatusBars = palette.isLightSurface
        controller.isAppearanceLightNavigationBars = palette.isLightSurface
    }
}
