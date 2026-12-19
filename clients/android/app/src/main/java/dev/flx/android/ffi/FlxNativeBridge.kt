// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ffi

/**
 * Kotlin JNI contract mirroring `packaging/ffi/flx_core.h` 1-to-1.
 * Native entry points are implemented in `app/src/main/cpp/flx_jni.c`.
 */
object FlxNativeBridge {
    init {
        System.loadLibrary("flx_jni")
    }

    /** Callback interface wired to `VpnService.protect(socketFd)` to prevent TUN routing loops. */
    fun interface ProtectSocketCallback {
        fun protectSocket(socketFd: Int): Boolean
    }

    // Exact 1:1 C-ABI symbol bindings from `packaging/ffi/flx_core.h`:
    external fun flx_abi_version(): Int
    external fun flx_engine_create(configJson: String): Long
    external fun flx_engine_destroy(engineHandle: Long)
    external fun flx_tunnel_set_protect_callback(
        engineHandle: Long,
        callback: ProtectSocketCallback?
    ): Int

    external fun flx_tunnel_start_with_fd(
        engineHandle: Long,
        tunFd: Int,
        configJson: String
    ): Int

    external fun flx_tunnel_stop(engineHandle: Long): Int
    external fun flx_engine_handle_rpc(
        engineHandle: Long,
        rpcRequestJson: String
    ): String

    external fun flx_ffi_l1_summary_json(): String
    external fun flx_string_free(nativePtr: Long)
    external fun flx_json_buffer_free(nativePtr: Long)

    // Wave 83-88 capability contract & Android <= 2 MB APK size guard
    const val MAX_APK_BUDGET_BYTES: Long = 2L * 1024L * 1024L
    const val L1_SUMMARY_SCHEMA_V1: String = "flx.ffi.l1_summary.v1"
    const val MULTIPATH_ROAM_TARGET_MS: Int = 300
    const val CAPTURE_HAR_VERSION: String = "1.2"
    const val ANTI_DPI_MORPH_MAX_OVERHEAD_PCT: Int = 15
    const val UTUN_SELF_HEAL_ROAM_TARGET_MS: Int = 300
    const val UNMEASURED_LATENCY_PLACEHOLDER: String = "—"

    /**
     * Zero fake `0 ms` latency formatter: unmeasured (`null`) or non-positive (`<= 0`)
     * probes MUST display `"—"` instead of `"0 ms"`.
     */
    fun formatLatencyMs(rttMs: Int?): String =
        if (rttMs != null && rttMs > 0) "$rttMs ms" else UNMEASURED_LATENCY_PLACEHOLDER

    /** Typed Wave 83-88 capability snapshot decoded from `flx_ffi_l1_summary_json()`. */
    data class L1CapabilitySummary(
        val schema: String = L1_SUMMARY_SCHEMA_V1,
        val protocolLadderTiers: List<String> = listOf(
            "quic_high_throughput",
            "stealth_tcp_utls",
            "covert_tunnel",
            "fallback"
        ),
        val strictHoldSupported: Boolean = true,
        val activeTunnelsObservability: Boolean = true,
        val splitDnsObservability: Boolean = true,
        val zeroFake0msProbe: Boolean = true,
        val multipathDtnEnabled: Boolean = true,
        val roamTargetMs: Int = MULTIPATH_ROAM_TARGET_MS,
        val boundedOutageQueue: Boolean = true,
        val failClosedPrivacyBypass: Boolean = true,
        val harVersion: String = CAPTURE_HAR_VERSION,
        val routing5dMnMultiExit: Boolean = true,
        val routing5dGeoHotReload: Boolean = true,
        val routing5dMagicDnsFlxIsolated: Boolean = true,
        val antiDpiMorphEnabled: Boolean = true,
        val antiDpiMorphMaxOverheadPct: Int = ANTI_DPI_MORPH_MAX_OVERHEAD_PCT,
        val utunSelfHealAntiLoopbackTcpUdpQuic: Boolean = true,
        val utunSelfHealRoamTargetMs: Int = UTUN_SELF_HEAL_ROAM_TARGET_MS,
        val natTraversalMultiStun: Boolean = true,
        val natTraversalUpnpPcp: Boolean = true,
        val natTraversalRelayZeroSecP2pUpgrade: Boolean = true
    )
}
