// SPDX-License-Identifier: Apache-2.0

/**
 * OHOS N-API declarations mirroring `packaging/ffi/flx_core.h` 1-to-1 for ArkTS
 * on HarmonyOS NEXT / PC / TV:
 *   - `libflx_ohos_napi.so` (C11 N-API glue in `src/main/cpp/flx_ohos_napi.c`)
 *   - `libflx_ffi.so`       (Rust `flx-ffi` N-API / C-ABI native core library)
 */
declare module 'libflx_ohos_napi.so' {
  export type FlxProtectCallback = (socketFd: number) => number;

  export function flx_abi_version(): number;
  export function flx_engine_create(configJson: string): bigint;
  export function flx_engine_destroy(engineHandle: bigint): void;
  export function flx_tunnel_set_protect_callback(
    engineHandle: bigint,
    callback: FlxProtectCallback | null
  ): number;
  export function flx_tunnel_start_with_fd(
    engineHandle: bigint,
    tunFd: number,
    configJson: string
  ): number;
  export function flx_tunnel_stop(engineHandle: bigint): number;
  export function flx_engine_handle_rpc(
    engineHandle: bigint,
    rpcRequestJson: string
  ): string;
  export function flx_ffi_l1_summary_json(): string;
  export function flx_string_free(nativePtr: bigint): void;
  export function flx_json_buffer_free(nativePtr: bigint): void;
}

declare module 'libflx_ffi.so' {
  export type FlxFfiProtectCallback = (socketFd: number) => number;

  export function flx_abi_version(): number;
  export function flx_engine_create(configJson: string): bigint;
  export function flx_engine_destroy(engineHandle: bigint): void;
  export function flx_tunnel_set_protect_callback(
    engineHandle: bigint,
    callback: FlxFfiProtectCallback | null
  ): number;
  export function flx_tunnel_start_with_fd(
    engineHandle: bigint,
    tunFd: number,
    configJson: string
  ): number;
  export function flx_tunnel_stop(engineHandle: bigint): number;
  export function flx_engine_handle_rpc(
    engineHandle: bigint,
    rpcRequestJson: string
  ): string;
  export function flx_ffi_l1_summary_json(): string;
  export function flx_string_free(nativePtr: bigint): void;
  export function flx_json_buffer_free(nativePtr: bigint): void;
}

/** Wave 83-85 typed capability contract returned by `flx_ffi_l1_summary_json()`. */
export interface FlxFfiL1SummaryPayload {
  schema: string;
  abi_version: number;
  protocol_ladder: {
    tiers: string[];
    default_tier: string;
    strict_hold_supported: boolean;
  };
  l1_observability: {
    active_tunnels: boolean;
    split_dns: boolean;
    zero_fake_0ms_probe: boolean;
  };
  multipath_dtn: {
    enabled: boolean;
    roam_target_ms: number;
    bounded_outage_queue: boolean;
  };
  capture_har: {
    fail_closed_privacy_bypass: boolean;
    har_version: string;
  };
}
