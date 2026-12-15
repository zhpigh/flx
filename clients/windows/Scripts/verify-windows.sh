#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Static & contract verification gate for clients/windows (runs on macOS/Linux/Windows).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WIN_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

required_files=(
    "FlxService/FlxCoreNative.cs"
    "FlxService/FlxWindowsService.cs"
    "FlxShell/FlxThemeTokens.cs"
    "FlxShell/FlxWave18Models.cs"
    "FlxShell/FlxRpcClient.cs"
    "FlxShell/FlxWindowsViews.cs"
    "FlxShell/MainWindow.xaml.cs"
    "FlxShell/FlxWindows.csproj"
    "Scripts/allow-windows-defender.ps1"
    "Installer/AppxManifest.xml"
    "Installer/flx-setup.iss"
)

for rel in "${required_files[@]}"; do
    if [[ ! -f "${WIN_DIR}/${rel}" ]]; then
        echo "FAIL: missing clients/windows/${rel}" >&2
        exit 1
    fi
done

if grep -rnE '\.ToInt32\s*\(\s*\)' "${WIN_DIR}" --include='*.cs' >/dev/null 2>&1; then
    echo "FAIL: forbidden .ToInt32() handle truncation found in C# sources" >&2
    exit 1
fi

for sym in flx_abi_version flx_engine_create flx_engine_destroy flx_tunnel_set_protect_callback flx_tunnel_start_with_fd flx_tunnel_stop flx_engine_handle_rpc flx_string_free flx_json_buffer_free; do
    if ! grep -q "${sym}" "${WIN_DIR}/FlxService/FlxCoreNative.cs"; then
        echo "FAIL: missing FFI symbol ${sym} in FlxCoreNative.cs" >&2
        exit 1
    fi
done

echo "PASS clients/windows/Scripts/verify-windows.sh (${#required_files[@]} files verified, Win64 IntPtr clean, FFI 9/9 aligned)"
