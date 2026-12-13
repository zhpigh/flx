// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.vpn

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import dev.flx.android.ffi.FlxNativeBridge

/** Split-tunneling policy supporting either allowlist or disallowlist per-app routing. */
data class SplitTunnelPolicy(
    val allowListPackages: List<String> = emptyList(),
    val disallowListPackages: List<String> = emptyList()
)

/**
 * Production Android `VpnService` hosting the flx TUN interface:
 * - Fake-IP `198.18.0.0/15` with `+1/+2/+3/+4` reserved host offsets.
 * - Per-app split-tunneling (`addDisallowedApplication` / `addAllowedApplication`).
 * - `protect(socketFd)` callback forwarded into `flx_core.h` to prevent routing loops.
 */
class FlxVpnService : VpnService() {
    companion object {
        const val ACTION_START = "dev.flx.android.vpn.START"
        const val ACTION_STOP = "dev.flx.android.vpn.STOP"
        const val EXTRA_CONFIG_JSON = "config_json"
        private const val CHANNEL_ID = "flx_tunnel_channel"
        private const val NOTIFICATION_ID = 10808
        private const val FAKE_IP_GATEWAY = "198.18.0.1"   // +1
        private const val FAKE_IP_DNS = "198.18.0.2"       // +2
        private const val DEFAULT_MTU = 1400
    }

    private var tunInterface: ParcelFileDescriptor? = null
    private var engineHandle: Long = 0L

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                teardownTunnel()
                stopSelf()
                return START_NOT_STICKY
            }
            else -> {
                val configJson = intent?.getStringExtra(EXTRA_CONFIG_JSON) ?: "{}"
                startForeground(NOTIFICATION_ID, buildNotification())
                establishAndStart(configJson, SplitTunnelPolicy())
                return START_STICKY
            }
        }
    }

    override fun onRevoke() {
        teardownTunnel()
        super.onRevoke()
    }

    override fun onDestroy() {
        teardownTunnel()
        super.onDestroy()
    }

    private fun establishAndStart(configJson: String, policy: SplitTunnelPolicy) {
        teardownTunnel()

        val builder = Builder()
            .setSession("flx")
            .setMtu(DEFAULT_MTU)
            .addAddress(FAKE_IP_GATEWAY, 15)
            .addDnsServer(FAKE_IP_DNS)
            .addRoute("0.0.0.0", 0)
            .addRoute("::", 0)

        applySplitTunnelPolicy(builder, policy)

        val pfd = builder.establish() ?: return
        tunInterface = pfd

        val handle = FlxNativeBridge.flx_engine_create(configJson)
        if (handle == 0L) {
            teardownTunnel()
            return
        }
        engineHandle = handle

        FlxNativeBridge.flx_tunnel_set_protect_callback(handle) { socketFd ->
            protect(socketFd)
        }

        val rc = FlxNativeBridge.flx_tunnel_start_with_fd(handle, pfd.fd, configJson)
        if (rc != 0) {
            teardownTunnel()
        }
    }

    private fun applySplitTunnelPolicy(builder: Builder, policy: SplitTunnelPolicy) {
        if (policy.allowListPackages.isNotEmpty()) {
            for (pkg in policy.allowListPackages) {
                if (pkg == packageName) continue
                try {
                    builder.addAllowedApplication(pkg)
                } catch (_: PackageManager.NameNotFoundException) {
                    // Skip uninstalled packages deterministically.
                }
            }
            return
        }

        // Always exclude flx itself to prevent self-tunnel loops.
        val excluded = (policy.disallowListPackages + packageName).distinct()
        for (pkg in excluded) {
            try {
                builder.addDisallowedApplication(pkg)
            } catch (_: PackageManager.NameNotFoundException) {
                // Ignore absent packages.
            }
        }
    }

    private fun teardownTunnel() {
        if (engineHandle != 0L) {
            FlxNativeBridge.flx_tunnel_stop(engineHandle)
            FlxNativeBridge.flx_engine_destroy(engineHandle)
            engineHandle = 0L
        }
        tunInterface?.close()
        tunInterface = null
    }

    private fun buildNotification(): Notification {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val mgr = getSystemService(NotificationManager::class.java)
            val channel = NotificationChannel(
                CHANNEL_ID,
                "flx Tunnel",
                NotificationManager.IMPORTANCE_LOW
            )
            mgr?.createNotificationChannel(channel)
            return Notification.Builder(this, CHANNEL_ID)
                .setContentTitle("flx")
                .setContentText("Tunnel active")
                .setOngoing(true)
                .build()
        }
        @Suppress("DEPRECATION")
        return Notification.Builder(this)
            .setContentTitle("flx")
            .setContentText("Tunnel active")
            .setOngoing(true)
            .build()
    }
}
