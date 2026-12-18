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
}
