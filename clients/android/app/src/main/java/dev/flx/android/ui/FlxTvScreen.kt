// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/**
 * Android TV 10-foot UI obeying all TV form-factor laws:
 * - Zero 1px hairlines; pure tonal surface elevation (#111316 -> #1C1F26 -> #272B35).
 * - 5% overscan safe margin (54dp vertical / 96dp horizontal).
 * - 3dp accent focus ring for D-pad navigation.
 * - Body typography >= 24sp, heading 38sp, zero emoji.
 */
@Composable
fun FlxTvScreen(
    state: FlxUiState,
    palette: FlxColorPalette = FlxTokens.Dark,
    onToggleConnection: () -> Unit,
    onSelectMode: (String) -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bgCanvas)
            .padding(
                horizontal = FlxTokens.TvOverscanInline,
                vertical = FlxTokens.TvOverscanBlock
            ),
        verticalArrangement = Arrangement.spacedBy(28.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(16.dp)
            ) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(8.dp))
                        .background(palette.bgElevated)
                        .padding(horizontal = 14.dp, vertical = 8.dp)
                ) {
                    BasicText(
                        text = state.exitIso,
                        style = TextStyle(
                            color = palette.textPrimary,
                            fontSize = FlxTokens.TvBodySize,
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.SemiBold
                        )
                    )
                }
                BasicText(
                    text = state.exitCity,
                    style = TextStyle(
                        color = palette.textPrimary,
                        fontSize = FlxTokens.TvHeadingSize,
                        fontWeight = FontWeight.SemiBold
                    )
                )
            }
            BasicText(
                text = if (state.connected) "${state.rttMs} ms  VLESS" else "Disconnected",
                style = TextStyle(
                    color = palette.textSecondary,
                    fontSize = FlxTokens.TvBodySize,
                    fontFamily = FontFamily.Monospace
                )
            )
        }

        // Primary D-pad focusable power CTA
        TvFocusableTile(
            label = if (state.connected) "Disconnect Tunnel" else "Connect Tunnel",
            palette = palette,
            isPrimary = true,
            onClick = onToggleConnection
        )

        // D-pad mode row with tonal elevation (no hairlines)
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(24.dp)
        ) {
            listOf("rule" to "Smart", "global" to "Global", "direct" to "Direct").forEach { (id, label) ->
                Box(modifier = Modifier.weight(1f)) {
                    TvFocusableTile(
                        label = label,
                        palette = palette,
                        isPrimary = false,
                        isSelected = state.routingMode == id,
                        onClick = { onSelectMode(id) }
                    )
                }
            }
        }
    }
}

@Composable
private fun TvFocusableTile(
    label: String,
    palette: FlxColorPalette,
    isPrimary: Boolean,
    isSelected: Boolean = false,
    onClick: () -> Unit
) {
    var focused by remember { mutableStateOf(false) }
    val surface = when {
        isPrimary -> palette.accent
        focused || isSelected -> palette.bgRaised
        else -> palette.bgElevated
    }
    val textColor = if (isPrimary) palette.accentContrast else palette.textPrimary

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 72.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(surface)
            .border(
                width = if (focused) FlxTokens.TvFocusRingWidth else 0.dp,
                color = if (focused) palette.accent else Color.Transparent,
                shape = RoundedCornerShape(14.dp)
            )
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .clickable(onClick = onClick)
            .padding(horizontal = 24.dp, vertical = 18.dp),
        contentAlignment = Alignment.Center
    ) {
        BasicText(
            text = label,
            style = TextStyle(
                color = textColor,
                fontSize = FlxTokens.TvBodySize,
                fontWeight = FontWeight.SemiBold
            )
        )
    }
}
