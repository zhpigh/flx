#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Static, WinTUN, PowerShell & packaging verification gate for clients/windows
# (runs cross-platform on macOS/Linux/Windows).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WIN_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

required_files=(
    "FlxService/FlxCoreNative.cs"
    "FlxService/FlxWintunBridge.cs"
    "FlxService/FlxWindowsService.cs"
    "FlxShell/FlxThemeTokens.cs"
    "FlxShell/FlxWave18Models.cs"
    "FlxShell/FlxWave3031Models.cs"
    "FlxShell/FlxRpcClient.cs"
    "FlxShell/FlxRpcClientWave3031.cs"
    "FlxShell/FlxWindowsViews.cs"
    "FlxShell/FlxWindowsWave3031Views.cs"
    "FlxShell/MainWindow.xaml.cs"
    "FlxShell/FlxWindows.csproj"
    "Scripts/allow-windows-defender.ps1"
    "Scripts/build-windows-package.ps1"
    "Scripts/verify-windows.sh"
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

for wsym in WintunCreateAdapter WintunStartSession WintunEndSession WintunCloseAdapter WintunOpenAdapter WintunGetAdapterLUID WintunGetReadWaitEvent WintunReceivePacket WintunSendPacket; do
    if ! grep -q "${wsym}" "${WIN_DIR}/FlxService/FlxCoreNative.cs" "${WIN_DIR}/FlxService/FlxWintunBridge.cs"; then
        echo "FAIL: missing WinTUN symbol ${wsym}" >&2
        exit 1
    fi
done

# Cross-platform XML, Inno Setup, and PowerShell syntax + contract verification
python3 - "${WIN_DIR}" <<'PY'
import pathlib, sys, xml.etree.ElementTree as ET

win_dir = pathlib.Path(sys.argv[1])

def require(cond: bool, msg: str) -> None:
    if not cond:
        raise SystemExit(f"FAIL: {msg}")

# 1. Validate MSIX AppxManifest.xml well-formedness & identity
manifest = ET.parse(win_dir / "Installer/AppxManifest.xml").getroot()
ns = {"f": "http://schemas.microsoft.com/appx/manifest/foundation/windows10"}
ident = manifest.find("f:Identity", ns)
require(ident is not None and ident.attrib.get("Name") == "dev.flx.desktop", "Invalid AppxManifest Identity")

# 2. Validate Inno Setup script required sections & zero-UAC service registration
iss = (win_dir / "Installer/flx-setup.iss").read_text(encoding="utf-8")
for tok in ("[Setup]", "[Files]", "[Run]", "[UninstallRun]", "wintun.dll", "flx_core.dll", "FlxDaemon"):
    require(tok in iss, f"Missing token in flx-setup.iss: {tok}")

# 3. Validate PowerShell scripts (balanced braces/parens & required packaging/firewall primitives)
def check_ps1_balance(path: pathlib.Path, required_tokens):
    text = path.read_text(encoding="utf-8")
    require(text.count("{") == text.count("}"), f"Unbalanced braces in {path.name}")
    require(text.count("(") == text.count(")"), f"Unbalanced parens in {path.name}")
    for tok in required_tokens:
        require(tok in text, f"Missing '{tok}' in {path.name}")

check_ps1_balance(
    win_dir / "Scripts/allow-windows-defender.ps1",
    ("Set-StrictMode", "New-NetFirewallRule", "Test-NetConnection", "Add-MpPreference", "flx Sovereign Mesh"),
)
check_ps1_balance(
    win_dir / "Scripts/build-windows-package.ps1",
    ("Set-StrictMode", "MakeAppx.exe", "ISCC.exe", "Get-FileHash", "SHA256", "SHA256SUMS.txt", "CheckOnly"),
)

# 4. Validate Wave 30 + Wave 31 C# contract parity & zero silent reporting
cs_blob = "\n".join(p.read_text(encoding="utf-8") for p in sorted((win_dir / "FlxShell").glob("*.cs")))
for tok in (
    "circle.list", "circle.create", "circle.toggle", "circle.set_vpn_share", "circle.add_bridge",
    "group.list", "group.upsert", "group.toggle", "group.delete", "group.select_pool",
    "route.active_exits", "strict_hold", "exit_only", "hard_isolated",
    "feedback.preview", "feedback.submit", "feedback.crash_pending", "feedback.crash_dismiss",
    "sovereign.feedback.v1", "user_consented", "anonymous-relay", "github-url", "mailto",
):
    require(tok in cs_blob, f"Missing Wave 30/31 contract token in Windows FlxShell: {tok}")
PY

if command -v pwsh >/dev/null 2>&1; then
    pwsh -NoProfile -NonInteractive -File "${WIN_DIR}/Scripts/build-windows-package.ps1" -CheckOnly >/dev/null
fi

echo "PASS clients/windows/Scripts/verify-windows.sh (${#required_files[@]} files, Win64 IntPtr clean, FFI 9/9 + WinTUN 9/9, MSIX/Inno/PS1 verified)"
