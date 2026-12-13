// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui

import android.app.UiModeManager
import android.content.Intent
import android.content.res.Configuration
import android.net.VpnService
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.flx.android.vpn.FlxVpnService

/**
 * Unified Android Mobile & Android TV launcher Activity.
 * - Synchronizes window background & system bars in `onCreate` before first frame (0ms FOUC).
 * - Routes D-pad TV devices to `FlxTvScreen` and handheld devices to `FlxMobileScreen`.
 */
class FlxMainActivity : ComponentActivity() {
    private var uiState by mutableStateOf(FlxUiState())

    private val vpnPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        if (result.resultCode == RESULT_OK) {
            startTunnelService()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        val systemDark = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
            Configuration.UI_MODE_NIGHT_YES
        val initialPalette = FlxTokens.resolve(uiState.themeId, systemDark)
        FlxTokens.syncSystemBars(this, initialPalette)

        super.onCreate(savedInstanceState)

        val uiModeManager = getSystemService(UI_MODE_SERVICE) as? UiModeManager
        val isTelevision = uiModeManager?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION

        setContent {
            val palette = FlxTokens.resolve(uiState.themeId, systemDark)
            if (isTelevision) {
                FlxTvScreen(
                    state = uiState,
                    palette = palette,
                    onToggleConnection = ::toggleTunnel,
                    onSelectMode = { mode -> uiState = uiState.copy(routingMode = mode) }
                )
            } else {
                FlxMobileScreen(
                    state = uiState,
                    palette = palette,
                    onToggleConnection = ::toggleTunnel,
                    onSelectMode = { mode -> uiState = uiState.copy(routingMode = mode) },
                    onSelectTheme = { theme ->
                        uiState = uiState.copy(themeId = theme)
                        FlxTokens.syncSystemBars(this, FlxTokens.resolve(theme, systemDark))
                    },
                    onSelectLocale = { loc -> uiState = uiState.copy(locale = loc) },
                    onPreemptAi = { uiState = uiState.copy(activeAiLeases = 0) }
                )
            }
        }
    }

    private fun toggleTunnel() {
        if (uiState.connected) {
            val stopIntent = Intent(this, FlxVpnService::class.java).apply {
                action = FlxVpnService.ACTION_STOP
            }
            startService(stopIntent)
            uiState = uiState.copy(connected = false)
            return
        }
        val prepareIntent = VpnService.prepare(this)
        if (prepareIntent != null) {
            vpnPermissionLauncher.launch(prepareIntent)
        } else {
            startTunnelService()
        }
    }

    private fun startTunnelService() {
        val startIntent = Intent(this, FlxVpnService::class.java).apply {
            action = FlxVpnService.ACTION_START
        }
        startForegroundService(startIntent)
        uiState = uiState.copy(connected = true)
    }
}
