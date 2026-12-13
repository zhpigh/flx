// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class FlxUiState(
    val connected: Boolean = false,
    val routingMode: String = "rule",
    val exitIso: String = "JP",
    val exitCity: String = "Tokyo",
    val rttMs: Int = 38,
    val activeAiLeases: Int = 0,
    val themeId: FlxThemeId = FlxThemeId.SYSTEM,
    val locale: String = "system"
)

/**
 * Minimalist Material3-free Jetpack Compose mobile shell.
 * Enforces 3:1 primary-to-secondary visual weight, 48dp touch targets, 16sp inputs,
 * zero 2x2 grids, zero emoji, and ISO 3166-1 alpha-2 country capsules.
 */
@Composable
fun FlxMobileScreen(
    state: FlxUiState,
    palette: FlxColorPalette,
    onToggleConnection: () -> Unit,
    onSelectMode: (String) -> Unit,
    onSelectTheme: (FlxThemeId) -> Unit,
    onSelectLocale: (String) -> Unit,
    onPreemptAi: () -> Unit
) {
    var localeQuery by remember { mutableStateOf("") }
    var showLocalePicker by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bgCanvas)
            .padding(horizontal = 20.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp)
    ) {
        // Header bar with theme & anti-lost BCP-47 locale selector triggers (>= 48dp height)
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            BasicText(
                text = "flx",
                style = TextStyle(
                    color = palette.textPrimary,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.SemiBold
                )
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Box(
                    modifier = Modifier
                        .heightIn(min = FlxTokens.MinTouchTarget)
                        .clip(RoundedCornerShape(999.dp))
                        .background(palette.bgSubtle)
                        .clickable {
                            val list = FlxThemeId.entries
                            val next = list[(list.indexOf(state.themeId) + 1) % list.size]
                            onSelectTheme(next)
                        }
                        .padding(horizontal = 14.dp),
                    contentAlignment = Alignment.Center
                ) {
                    BasicText(
                        text = state.themeId.rawId,
                        style = TextStyle(color = palette.textSecondary, fontSize = 13.sp)
                    )
                }
                Box(
                    modifier = Modifier
                        .heightIn(min = FlxTokens.MinTouchTarget)
                        .clip(RoundedCornerShape(999.dp))
                        .background(palette.bgSubtle)
                        .clickable { showLocalePicker = !showLocalePicker }
                        .padding(horizontal = 14.dp),
                    contentAlignment = Alignment.Center
                ) {
                    BasicText(
                        text = state.locale,
                        style = TextStyle(color = palette.textSecondary, fontSize = 13.sp)
                    )
                }
            }
        }

        // Primary Control Stage (~75% visual weight)
        Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .background(palette.bgSubtle)
                        .padding(horizontal = 8.dp, vertical = 4.dp)
                ) {
                    BasicText(
                        text = state.exitIso,
                        style = TextStyle(
                            color = palette.textPrimary,
                            fontSize = 13.sp,
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.SemiBold
                        )
                    )
                }
                BasicText(
                    text = state.exitCity,
                    style = TextStyle(
                        color = palette.textPrimary,
                        fontSize = FlxTokens.MobileHeadingSize,
                        fontWeight = FontWeight.SemiBold
                    )
                )
            }

            BasicText(
                text = if (state.connected) "${state.rttMs} ms  VLESS  198.18.0.1" else "Disconnected",
                style = TextStyle(
                    color = palette.textSecondary,
                    fontSize = 14.sp,
                    fontFamily = FontFamily.Monospace
                )
            )

            // Singular high-contrast primary CTA
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 52.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(palette.accent)
                    .clickable(onClick = onToggleConnection),
                contentAlignment = Alignment.Center
            ) {
                BasicText(
                    text = if (state.connected) "Disconnect" else "Connect",
                    style = TextStyle(
                        color = palette.accentContrast,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.SemiBold
                    )
                )
            }

            // Three-state segmented routing mode capsule
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(palette.bgSubtle)
                    .padding(4.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                listOf("rule" to "Smart", "global" to "Global", "direct" to "Direct").forEach { (id, label) ->
                    val active = state.routingMode == id
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .heightIn(min = FlxTokens.MinTouchTarget)
                            .clip(RoundedCornerShape(8.dp))
                            .background(if (active) palette.bgRaised else palette.bgSubtle)
                            .clickable { onSelectMode(id) },
                        contentAlignment = Alignment.Center
                    ) {
                        BasicText(
                            text = label,
                            style = TextStyle(
                                color = if (active) palette.textPrimary else palette.textSecondary,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Medium
                            )
                        )
                    }
                }
            }
        }

        if (showLocalePicker) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(palette.bgElevated)
                    .padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                BasicTextField(
                    value = localeQuery,
                    onValueChange = { localeQuery = it },
                    textStyle = TextStyle(
                        color = palette.textPrimary,
                        fontSize = FlxTokens.InputFontSize
                    ),
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = FlxTokens.MinTouchTarget)
                        .clip(RoundedCornerShape(8.dp))
                        .background(palette.bgSubtle)
                        .padding(12.dp)
                )
                listOf("system" to "Follow System", "zh-Hans" to "简体中文", "en" to "English", "ja" to "日本語", "ar" to "العربية")
                    .filter { localeQuery.isBlank() || it.first.contains(localeQuery, true) || it.second.contains(localeQuery, true) }
                    .forEach { (code, endonym) ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = FlxTokens.MinTouchTarget)
                                .clickable {
                                    onSelectLocale(code)
                                    showLocalePicker = false
                                },
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            BasicText(text = endonym, style = TextStyle(color = palette.textPrimary, fontSize = 15.sp))
                            BasicText(text = code, style = TextStyle(color = palette.textSecondary, fontSize = 12.sp, fontFamily = FontFamily.Monospace))
                        }
                    }
            }
        }

        Spacer(modifier = Modifier.height(4.dp))

        // Quiet Secondary Hairline Row (~25% visual weight)
        Box(modifier = Modifier.fillMaxWidth().height(1.dp).background(palette.borderHairline))
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = FlxTokens.MinTouchTarget),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            BasicText(
                text = "AI Temporary Leases",
                style = TextStyle(color = palette.textPrimary, fontSize = FlxTokens.MobileBodySize)
            )
            if (state.activeAiLeases == 0) {
                BasicText(
                    text = "None active",
                    style = TextStyle(color = palette.textSecondary, fontSize = 13.sp)
                )
            } else {
                BasicText(
                    text = "Preempt & Rollback",
                    style = TextStyle(color = palette.statusAmber, fontSize = 13.sp, fontWeight = FontWeight.SemiBold),
                    modifier = Modifier.clickable(onClick = onPreemptAi)
                )
            }
        }
        Box(modifier = Modifier.fillMaxWidth().height(1.dp).background(palette.borderHairline))
    }
}
