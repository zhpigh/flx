// SPDX-License-Identifier: Apache-2.0

/**
 * OHOS N-API declaration module (`libflx_ohos_napi.so`) mirroring
 * `packaging/ffi/flx_core.h` 1-to-1 for ArkTS on HarmonyOS NEXT / PC / TV.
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
  export function flx_string_free(nativePtr: bigint): void;
  export function flx_json_buffer_free(nativePtr: bigint): void;
}
