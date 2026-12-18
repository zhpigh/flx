// SPDX-License-Identifier: Apache-2.0

export type FlxFfiProtectCallback = (socketFd: number) => number;

export const flx_abi_version: () => number;
export const flx_engine_create: (configJson: string) => bigint;
export const flx_engine_destroy: (engineHandle: bigint) => void;
export const flx_tunnel_set_protect_callback: (
  engineHandle: bigint,
  callback: FlxFfiProtectCallback | null
) => number;
export const flx_tunnel_start_with_fd: (
  engineHandle: bigint,
  tunFd: number,
  configJson: string
) => number;
export const flx_tunnel_stop: (engineHandle: bigint) => number;
export const flx_engine_handle_rpc: (
  engineHandle: bigint,
  rpcRequestJson: string
) => string;
export const flx_ffi_l1_summary_json: () => string;
export const flx_string_free: (nativePtr: bigint) => void;
export const flx_json_buffer_free: (nativePtr: bigint) => void;
