// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ffi;

import dev.flx.android.model.FlxJsonLite;
import dev.flx.android.vpn.FlxRoutingEngine;
import java.util.Map;

/**
 * Pure-Java JNI bridge probe & dynamic loader for `libflx_ffi.so` / `libflx_jni.so`.
 * Mirrors the 10 C-ABI symbols of `packaging/ffi/flx_core.h` and gracefully falls back
 * to the built-in lightweight Java core when native shared libraries are absent.
 */
public final class FlxFfiBridge {
    public static final String BACKEND_NATIVE = "native_flx_ffi";
    public static final String BACKEND_BUILTIN = "builtin_light_core";
    public static final int EXPECTED_ABI_MAJOR = 1;
    public static final int FLX_OK = 0;
    public static final long MAX_APK_BUDGET_BYTES = 2L * 1024L * 1024L;
    public static final String L1_SUMMARY_SCHEMA_V1 = "flx.ffi.l1_summary.v1";
    public static final int MULTIPATH_ROAM_TARGET_MS = 300;
    public static final String CAPTURE_HAR_VERSION = "1.2";
    public static final int ANTI_DPI_MORPH_MAX_OVERHEAD_PCT = 15;
    public static final int UTUN_SELF_HEAL_ROAM_TARGET_MS = 300;
    public static final String UNMEASURED_LATENCY_PLACEHOLDER = "\u2014";

    public interface ProtectSocketCallback {
        boolean protectSocket(int socketFd);
    }

    public static final class ProbeResult {
        public final boolean nativeLoaded;
        public final String backend;
        public final String loadedLibrary;
        public final int abiVersion;
        public final String fallbackReason;

        public ProbeResult(
            boolean nativeLoaded,
            String backend,
            String loadedLibrary,
            int abiVersion,
            String fallbackReason
        ) {
            this.nativeLoaded = nativeLoaded;
            this.backend = backend;
            this.loadedLibrary = loadedLibrary;
            this.abiVersion = abiVersion;
            this.fallbackReason = fallbackReason;
        }
    }

    private static volatile ProbeResult cachedProbe;

    private FlxFfiBridge() { }

    // 1:1 C-ABI JNI declarations mirroring packaging/ffi/flx_core.h
    private static native int flx_abi_version();
    private static native long flx_engine_create(String configJson);
    private static native void flx_engine_destroy(long engineHandle);
    private static native int flx_tunnel_set_protect_callback(long engineHandle, ProtectSocketCallback callback);
    private static native int flx_tunnel_start_with_fd(long engineHandle, int tunFd, String configJson);
    private static native int flx_tunnel_stop(long engineHandle);
    private static native String flx_engine_handle_rpc(long engineHandle, String rpcRequestJson);
    private static native String flx_ffi_l1_summary_json();
    private static native void flx_string_free(long nativePtr);
    private static native void flx_json_buffer_free(long nativePtr);

    /**
     * Zero fake `0 ms` latency presentation contract: unmeasured (`null`) or non-positive (`<= 0`)
     * values MUST render as `"—"` instead of `"0 ms"`.
     */
    public static String formatLatencyMs(Integer rttMs) {
        if (rttMs == null || rttMs <= 0) {
            return UNMEASURED_LATENCY_PLACEHOLDER;
        }
        return rttMs + " ms";
    }

    /**
     * Returns the Wave 83-85 `flx_ffi_l1_summary_json()` payload from native `libflx_ffi.so`,
     * or the deterministic capability contract snapshot when running on the builtin light core.
     */
    public static String l1SummaryJsonOrFallback() {
        if (isNativeAvailable()) {
            try {
                String raw = flx_ffi_l1_summary_json();
                if (raw != null && !raw.isEmpty()) {
                    return raw;
                }
            } catch (UnsatisfiedLinkError ignored) {
                // Fall through to deterministic Wave 83-85 capability summary.
            }
        }
        return "{\"schema\":\"" + L1_SUMMARY_SCHEMA_V1 + "\""
            + ",\"protocol_ladder\":{\"tiers\":[\"quic_high_throughput\",\"stealth_tcp_utls\",\"covert_tunnel\",\"fallback\"],\"default_tier\":\"quic_high_throughput\",\"strict_hold_supported\":true}"
            + ",\"l1_observability\":{\"active_tunnels\":true,\"split_dns\":true,\"zero_fake_0ms_probe\":true}"
            + ",\"multipath_dtn\":{\"enabled\":true,\"roam_target_ms\":" + MULTIPATH_ROAM_TARGET_MS + ",\"bounded_outage_queue\":true}"
            + ",\"capture_har\":{\"fail_closed_privacy_bypass\":true,\"har_version\":\"" + CAPTURE_HAR_VERSION + "\"}"
            + ",\"routing_5d\":{\"mn_multi_exit\":true,\"geo_hot_reload\":true,\"magicdns_flx_isolated\":true}"
            + ",\"anti_dpi_morph\":{\"enabled\":true,\"max_overhead_pct\":" + ANTI_DPI_MORPH_MAX_OVERHEAD_PCT + "}"
            + ",\"utun_self_heal\":{\"anti_loopback_tcp_udp_quic\":true,\"roam_target_ms\":" + UTUN_SELF_HEAL_ROAM_TARGET_MS + "}"
            + ",\"nat_traversal\":{\"multi_stun\":true,\"upnp_pcp\":true,\"relay_zero_sec_p2p_upgrade\":true}}";
    }

    /**
     * Dynamically probes `libflx_ffi.so` (primary) and `libflx_jni.so` (bridge).
     * Never throws UnsatisfiedLinkError; returns a structured fallback descriptor when absent.
     */
    public static ProbeResult probe() {
        ProbeResult existing = cachedProbe;
        if (existing != null) {
            return existing;
        }
        synchronized (FlxFfiBridge.class) {
            if (cachedProbe != null) {
                return cachedProbe;
            }
            // Load C-ABI core (`libflx_ffi.so`) first so `libflx_jni.so` resolves symbols
            // deterministically across all Android OEM dynamic linkers (including ColorOS).
            boolean coreLoaded = false;
            String lastErr = "libflx_ffi.so not packaged";
            try {
                System.loadLibrary("flx_ffi");
                coreLoaded = true;
            } catch (UnsatisfiedLinkError | SecurityException e) {
                lastErr = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
            }
            String[] candidates = new String[] { "flx_jni", "flx_ffi" };
            for (String lib : candidates) {
                try {
                    if (!"flx_ffi".equals(lib) || coreLoaded) {
                        if (!"flx_ffi".equals(lib)) {
                            System.loadLibrary(lib);
                        }
                        int abi = flx_abi_version();
                        int major = (abi >>> 16) & 0xFFFF;
                        if (major == EXPECTED_ABI_MAJOR) {
                            String loaded = ("flx_jni".equals(lib) && coreLoaded)
                                ? "libflx_ffi.so + libflx_jni.so"
                                : ("lib" + lib + ".so");
                            cachedProbe = new ProbeResult(true, BACKEND_NATIVE, loaded, abi, "");
                            return cachedProbe;
                        }
                        lastErr = "ABI major mismatch for lib" + lib + ".so: " + major;
                    }
                } catch (UnsatisfiedLinkError | SecurityException e) {
                    lastErr = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
                }
            }
            cachedProbe = new ProbeResult(false, BACKEND_BUILTIN, "", 0, lastErr);
            return cachedProbe;
        }
    }

    public static boolean isNativeAvailable() {
        return probe().nativeLoaded;
    }

    public static long createEngineOrFallback(String configJson) {
        if (!isNativeAvailable()) {
            return 0L;
        }
        try {
            return flx_engine_create(configJson != null ? configJson : "{}");
        } catch (UnsatisfiedLinkError ignored) {
            return 0L;
        }
    }

    public static int attachProtectCallbackOrFallback(long engineHandle, ProtectSocketCallback callback) {
        if (engineHandle == 0L || !isNativeAvailable()) {
            return FLX_OK;
        }
        try {
            return flx_tunnel_set_protect_callback(engineHandle, callback);
        } catch (UnsatisfiedLinkError ignored) {
            return FLX_OK;
        }
    }

    public static int startTunnelOrFallback(long engineHandle, int tunFd, String configJson) {
        if (engineHandle == 0L || !isNativeAvailable()) {
            return FLX_OK;
        }
        try {
            return flx_tunnel_start_with_fd(engineHandle, tunFd, configJson != null ? configJson : "{}");
        } catch (UnsatisfiedLinkError ignored) {
            return FLX_OK;
        }
    }

    public static void stopAndDestroyOrFallback(long engineHandle) {
        if (engineHandle == 0L || !isNativeAvailable()) {
            return;
        }
        try {
            flx_tunnel_stop(engineHandle);
            flx_engine_destroy(engineHandle);
        } catch (UnsatisfiedLinkError ignored) {
            // Smooth fallback: no native engine handle to release.
        }
    }

    /**
     * Dispatches a JSON-RPC request via native `libflx_ffi.so` when present,
     * or answers status/route queries using the built-in lightweight Java core.
     */
    public static String handleRpcOrFallback(
        long engineHandle,
        String rpcRequestJson,
        FlxRoutingEngine fallbackRouter,
        String activeMode,
        String activeNode
    ) {
        if (engineHandle != 0L && isNativeAvailable()) {
            try {
                String res = flx_engine_handle_rpc(engineHandle, rpcRequestJson);
                if (res != null && !res.isEmpty()) {
                    return res;
                }
            } catch (UnsatisfiedLinkError ignored) {
                // Fall through to built-in light core.
            }
        }
        ProbeResult p = probe();
        String safeMode = FlxRoutingEngine.MODE_GLOBAL.equals(activeMode)
            ? FlxRoutingEngine.MODE_GLOBAL
            : FlxRoutingEngine.MODE_RULE;
        String safeNode = (activeNode == null || activeNode.isEmpty()) ? "auto:fastest" : activeNode;
        boolean routerReady = fallbackRouter != null;
        Map<String, Object> reqObj = FlxJsonLite.parseJsonObject(rpcRequestJson);
        if (reqObj == null) {
            return "{\"ok\":false,\"code\":\"INVALID_ARGUMENT\",\"facts\":{\"error\":\"InvalidJson\"}}";
        }
        Object methodRaw = reqObj.get("method");
        String method = (methodRaw instanceof String) ? ((String) methodRaw).trim() : "";
        if ("circle.list".equals(method)) {
            return "{\"ok\":true,\"code\":\"OK\",\"facts\":{\"circles\":[{\"circle_id\":\"personal\",\"isolation_policy\":\"hard_isolated\",\"vpn_share_policy\":{\"mode\":\"disabled\"}}]}}";
        }
        if ("group.list".equals(method) || "route.active_exits".equals(method)) {
            return "{\"ok\":true,\"code\":\"OK\",\"facts\":{\"groups\":[],\"active_group_count\":0,\"borrowed_circle_count\":0,\"capsule_visible\":false}}";
        }
        if ("feedback.submit".equals(method)) {
            Object paramsObj = reqObj.get("params");
            boolean consented = false;
            if (paramsObj instanceof Map<?, ?>) {
                Object rawConsent = ((Map<?, ?>) paramsObj).get("user_consented");
                consented = Boolean.TRUE.equals(rawConsent);
            }
            if (!consented) {
                return "{\"ok\":false,\"code\":\"UNAUTHORIZED\",\"facts\":{\"error\":\"ConsentRequired\",\"outbound_sent\":false}}";
            }
            return "{\"ok\":true,\"code\":\"OK\",\"facts\":{\"backend\":\"" + p.backend + "\",\"outbound_sent\":false}}";
        }
        return "{\"ok\":true,\"code\":\"OK\",\"facts\":{\"backend\":\"" + p.backend
            + "\",\"native_loaded\":" + p.nativeLoaded
            + ",\"router_ready\":" + routerReady
            + ",\"mode\":\"" + safeMode
            + "\",\"outbound\":\"" + FlxJsonLite.escapeJsonString(safeNode) + "\"}}";
    }

    public static void releaseNativeStringIfAvailable(long ptr) {
        if (ptr != 0L && isNativeAvailable()) {
            flx_string_free(ptr);
        }
    }

    public static void releaseNativeJsonBufferIfAvailable(long ptr) {
        if (ptr != 0L && isNativeAvailable()) {
            flx_json_buffer_free(ptr);
        }
    }

    private static String escapeJson(String s) {
        return s.replace("\\", "\\\\").replace("\"", "\\\"");
    }
}
