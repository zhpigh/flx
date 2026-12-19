/*
 * SPDX-License-Identifier: Apache-2.0
 *
 * flx Unified C-ABI FFI Contract
 *
 * Shared zero-drift C11/C++ ABI consumed by:
 *   - Apple platforms (iOS / tvOS / macOS via XCFramework + module.modulemap)
 *   - Android (JNI bridge -> libflx_core.so)
 *   - HarmonyOS NEXT / PC / TV (OHOS N-API -> libflx_core.so)
 *   - Windows (P/Invoke -> flx_core.dll)
 *   - Linux (dlopen / FFI -> libflx_core.so)
 *
 * Memory & Thread-Safety Contract:
 *   1. All `const char *` input strings MUST be valid NUL-terminated UTF-8 and
 *      are borrowed strictly for the duration of the call.
 *   2. Every heap-allocated string returned by `flx_engine_handle_rpc` MUST be
 *      released via `flx_json_buffer_free` (or `flx_string_free` for raw char*).
 *   3. `flx_engine_t *` is thread-safe for concurrent `flx_engine_handle_rpc`
 *      calls; `flx_engine_destroy` must only be called once all calls complete.
 *   4. TUN file descriptors passed to `flx_tunnel_start_with_fd` remain owned
 *      by the platform VPN service unless `dup`'d internally by the core.
 */

#ifndef FLX_CORE_H
#define FLX_CORE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#if defined(_WIN32) || defined(__CYGWIN__)
  #ifdef FLX_CORE_EXPORTS
    #define FLX_API __declspec(dllexport)
  #else
    #define FLX_API __declspec(dllimport)
  #endif
#elif defined(__GNUC__) || defined(__clang__)
  #define FLX_API __attribute__((visibility("default")))
#else
  #define FLX_API
#endif

/** Semantic ABI version macros packed as (MAJOR << 16) | (MINOR << 8) | PATCH. */
#define FLX_FFI_ABI_MAJOR 1u
#define FLX_FFI_ABI_MINOR 0u
#define FLX_FFI_ABI_PATCH 0u
#define FLX_FFI_ABI_PACKED \
    (((uint32_t)FLX_FFI_ABI_MAJOR << 16) | \
     ((uint32_t)FLX_FFI_ABI_MINOR << 8)  | \
     ((uint32_t)FLX_FFI_ABI_PATCH))

/**
 * Standard C-ABI status codes.
 * Machine-stable values aligned with `flx_i18n::ResponseCode`.
 */
typedef enum flx_status {
    FLX_OK                  =  0,
    FLX_ERR_INVALID_ARG     = -1,
    FLX_ERR_UNAUTHORIZED    = -2,
    FLX_ERR_NOT_READY       = -3,
    FLX_ERR_ALREADY_RUNNING = -4,
    FLX_ERR_TUN_FAILED      = -5,
    FLX_ERR_RPC_FAILED      = -6,
    FLX_ERR_CONFLICT        = -7,
    FLX_ERR_OUT_OF_MEMORY   = -8,
    FLX_ERR_INTERNAL        = -99
} flx_status_t;

/** Opaque handle to an embedded flx core engine instance. */
typedef struct flx_engine flx_engine_t;

/**
 * Cross-platform tunnel handle type:
 * - Unix (iOS, tvOS, macOS, Android, HarmonyOS, Linux): holds a POSIX file descriptor (`int`).
 * - Windows (x64 / ARM64 / x86): holds a lossless pointer-sized `WINTUN_SESSION_HANDLE` / `HANDLE`.
 */
typedef intptr_t flx_tun_handle_t;

/**
 * Platform socket-protection callback invoked before outbound dials so
 * Android `VpnService.protect(fd)` / HarmonyOS `vpnConnection.protect(fd)` /
 * iOS interface binding prevents routing loops.
 *
 * Returns `FLX_OK` (0) on success, or a negative `flx_status_t` error code.
 */
typedef int32_t (*flx_tunnel_protect_callback)(int32_t socket_fd, void *user_data);

/**
 * Owned UTF-8 JSON buffer carrying a Dual-Layer ResponseEnvelope
 * (`ok`, `code`, `facts`, `active_locale`, `direction`, `message_key`,
 * `params`, `message`, `next_action`, `diagnostic`).
 *
 * Caller MUST free with `flx_json_buffer_free(buf)` even on error status.
 */
typedef struct flx_json_buffer {
    char   *data;        /**< NUL-terminated UTF-8 JSON payload, or NULL. */
    size_t  len;         /**< Byte length excluding trailing NUL byte. */
    int32_t status_code; /**< `flx_status_t` transport result code. */
} flx_json_buffer_t;

/**
 * Returns the packed ABI version (`FLX_FFI_ABI_PACKED`).
 * Clients MUST check `(flx_abi_version() >> 16) == FLX_FFI_ABI_MAJOR`.
 */
FLX_API uint32_t flx_abi_version(void);

/**
 * Allocates and initializes a new flx core engine from UTF-8 JSON config.
 * Returns NULL if `config_json` is invalid or allocation fails.
 */
FLX_API flx_engine_t *flx_engine_create(const char *config_json);

/**
 * Stops any active tunnel and releases all memory owned by `engine`.
 * Passing NULL is a safe no-op.
 */
FLX_API void flx_engine_destroy(flx_engine_t *engine);

/**
 * Registers the platform socket-protection callback used to prevent TUN loops.
 * Passing `cb == NULL` clears the callback.
 */
FLX_API int32_t flx_tunnel_set_protect_callback(
    flx_engine_t *engine,
    flx_tunnel_protect_callback cb,
    void *user_data
);

/**
 * Starts packet tunneling using a platform-provided tunnel handle:
 * - Unix (iOS/tvOS utun fd, Android ParcelFileDescriptor.fd, HarmonyOS VPN fd,
 *   Linux `/dev/net/tun` fd): POSIX file descriptor cast to `flx_tun_handle_t`.
 * - Windows: pointer-sized `WINTUN_SESSION_HANDLE` passed losslessly via `intptr_t`.
 *
 * `config_json` may carry Fake-IP subnet (`198.18.0.0/15`, reserved offsets
 * `+1/+2/+3/+4`), excluded LAN routes, DNS servers, and routing mode.
 */
FLX_API int32_t flx_tunnel_start_with_fd(
    flx_engine_t *engine,
    flx_tun_handle_t tun_handle,
    const char *config_json
);

/**
 * Gracefully stops the active packet tunnel while keeping the engine alive.
 */
FLX_API int32_t flx_tunnel_stop(flx_engine_t *engine);

/**
 * Executes a JSON-RPC 2.0 request (`RpcRequest`) against the engine and
 * returns a Dual-Layer `RpcResponse` (`ResponseEnvelope`) in `flx_json_buffer_t`.
 *
 * Supported methods match `flx-daemon` (`status`, `nodes.list`, `node.select`,
 * `mode.set`, `tx.confirm`, `rollback`, `diagnose`, `lease.list`,
 * `human.preempt`, `isolated_proxy.list`, `preferences.set`, `audit.list`).
 */
FLX_API flx_json_buffer_t flx_engine_handle_rpc(
    flx_engine_t *engine,
    const char *rpc_request_json
);

/**
 * Returns a heap-allocated NUL-terminated UTF-8 JSON summary of core L1
 * capabilities (`protocol_ladder` including `strict_hold_supported`,
 * `pq_hybrid`, `l1_pipes`, `l1_observability` with `active_tunnels` /
 * `split_dns` / `zero_fake_0ms_probe`, `multipath_dtn` with
 * `roam_target_ms: 300` / `bounded_outage_queue`, `capture_har` with
 * `fail_closed_privacy_bypass` / `har_version: "1.2"`, `routing_5d` with
 * `mn_multi_exit` / `geo_hot_reload` / `magicdns_flx_isolated`,
 * `anti_dpi_morph` with `enabled` / `max_overhead_pct: 15`,
 * `utun_self_heal` with `anti_loopback_tcp_udp_quic` / `roam_target_ms: 300`,
 * `nat_traversal` with `multi_stun` / `upnp_pcp` / `relay_zero_sec_p2p_upgrade`,
 * and `routing_modes`).
 *
 * Caller MUST release the returned pointer with `flx_string_free`.
 */
FLX_API char *flx_ffi_l1_summary_json(void);

/**
 * Releases a NUL-terminated UTF-8 string allocated by flx core.
 * Passing NULL or an already-freed pointer is a safe no-op.
 */
FLX_API void flx_string_free(char *ptr);

/**
 * Releases the `data` buffer inside a `flx_json_buffer_t` returned by
 * `flx_engine_handle_rpc`. Passing a buffer with `data == NULL` is a no-op.
 */
FLX_API void flx_json_buffer_free(flx_json_buffer_t buf);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* FLX_CORE_H */
