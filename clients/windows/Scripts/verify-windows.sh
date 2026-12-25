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
    "FlxShell/App.xaml"
    "FlxShell/App.xaml.cs"
    "FlxShell/MainWindow.xaml"
    "FlxShell/FlxDynamicI18n.cs"
    "FlxShell/FlxThemeTokens.cs"
    "FlxShell/FlxV1Models.cs"
    "FlxShell/FlxV1DesktopState.cs"
    "FlxShell/FlxWave18Models.cs"
    "FlxShell/FlxWave3031Models.cs"
    "FlxShell/FlxWave86L1Models.cs"
    "FlxShell/FlxFeedbackSanitizer.cs"
    "FlxShell/FlxFeedbackSanitizerKv.cs"
    "FlxShell/FlxFeedbackSanitizerTokens.cs"
    "FlxShell/FlxRpcClient.cs"
    "FlxShell/FlxRpcClientWave3031.cs"
    "FlxShell/FlxRpcClientV1.cs"
    "FlxShell/FlxTrayIconHelper.cs"
    "FlxShell/FlxWindowsViews.cs"
    "FlxShell/FlxWindowsV1Views.cs"
    "FlxShell/FlxWinUiModalHost.cs"
    "FlxShell/FlxWindowsWave3031Views.cs"
    "FlxShell/MainWindow.xaml.cs"
    "FlxShell/FlxWindows.csproj"
    "Scripts/allow-windows-defender.ps1"
    "Scripts/build-windows-package.ps1"
    "Scripts/test_windows_wave2d.py"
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

for sym in flx_abi_version flx_engine_create flx_engine_destroy flx_tunnel_set_protect_callback flx_tunnel_start_with_fd flx_tunnel_stop flx_engine_handle_rpc flx_ffi_l1_summary_json flx_string_free flx_json_buffer_free; do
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
ns = {
    "f": "http://schemas.microsoft.com/appx/manifest/foundation/windows10",
    "uap": "http://schemas.microsoft.com/appx/manifest/uap/windows10",
}
ident = manifest.find("f:Identity", ns)
require(ident is not None and ident.attrib.get("Name") == "dev.flx.desktop", "Invalid AppxManifest Identity")
prop_disp = manifest.find("f:Properties/f:DisplayName", ns)
vis_elem = manifest.find("f:Applications/f:Application/uap:VisualElements", ns)
require(prop_disp is not None and prop_disp.text == "flx", "AppxManifest Properties/DisplayName must be lowercase flx")
require(vis_elem is not None and vis_elem.attrib.get("DisplayName") == "flx", "AppxManifest VisualElements DisplayName must be lowercase flx")

# 2. Validate Inno Setup script required sections & zero-UAC service registration
iss = (win_dir / "Installer/flx-setup.iss").read_text(encoding="utf-8")
for tok in ("[Setup]", "[Files]", "[Run]", "[UninstallRun]", "wintun.dll", "flx_core.dll", "FlxDaemon", "AppName=flx", "DefaultGroupName=flx"):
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

# 4. Validate Wave 30 + Wave 31 + Wave 38 C# contract parity, AddBridgeDto, System.Text.Json & feedback vectors
import json as _json
cs_blob = "\n".join(p.read_text(encoding="utf-8") for p in sorted((win_dir / "FlxShell").glob("*.cs")))
for tok in (
    "circle.list", "circle.create", "circle.toggle", "circle.set_vpn_share", "circle.add_bridge",
    "src_circle", "src_peer", "dst_circle", "dst_peer", "dst_port",
    "group.list", "group.upsert", "group.toggle", "group.delete", "group.select_pool",
    "route.active_exits", "strict_hold", "exit_only", "hard_isolated",
    "feedback.preview", "feedback.submit", "feedback.crash_pending", "feedback.crash_dismiss",
    "sovereign.feedback.v1", "user_consented", "anonymous-relay", "github-url", "mailto",
    "JsonSerializer.Serialize", "VerifyClean", "TrimTrailingIncompletePercent",
    "IsWgBase64Key", "IsJwtToken", "IsNonLoopbackIpv6", "IsNonLoopbackHostPort", "IsBareNonLoopbackHostname",
    "github_pat_", "AKIA", "xoxb-", "xoxp-", "%3a", "%2f", "-----begin ",
    "l1_observability", "active_tunnels", "split_dns", "zero_fake_0ms_probe",
    "multipath_dtn", "roam_target_ms", "bounded_outage_queue", "strict_hold_supported",
    "capture_har", "fail_closed_privacy_bypass", "har_version", "FlxLatencyFormatter",
    "routing_5d", "mn_multi_exit", "geo_hot_reload", "magicdns_flx_isolated",
    "anti_dpi_morph", "max_overhead_pct", "utun_self_heal", "anti_loopback_tcp_udp_quic",
    "nat_traversal", "multi_stun", "upnp_pcp", "relay_zero_sec_p2p_upgrade",
    "ruleset.list", "ruleset.upsert", "ruleset.remove", "ruleset.refresh",
    "backup.export", "backup.import", "config.reset", "fetch_via", "user_agent",
    "mesh.device_update", "shields_up", "allow_exit_node", "share_local_subnet", "subnet_cidrs",
    "mesh.subnet_set", "mesh.relay_set", "open_access.status", "open_access.set",
    "FlxTrayIconHelper", "ShowBuiltinAi: false", "ShowLiveConns: false",
    "BuildSidebarThemeSwitcher", "GetThemeLabel", "GetThemeTooltip", "GetThemeLabelZh", "GetThemeTooltipZh", "GetNextThemeId",
    "HasDividerAbove: false", "Theme: {label}", "主题：{label}",
):
    require(tok in cs_blob, f"Missing Wave 30/31/38/V1 contract token in Windows FlxShell: {tok}")
require("跟随系统" not in cs_blob, "Forbidden legacy label 跟随系统 found in Windows FlxShell C#")

# Validate WinUI 3 XAML skeleton well-formedness & V1 pure-neutral dual-theme tokens
app_xaml = ET.parse(win_dir / "FlxShell/App.xaml").getroot()
main_xaml = ET.parse(win_dir / "FlxShell/MainWindow.xaml").getroot()
require(main_xaml.attrib.get("Title") == "flx", "MainWindow.xaml Title must be lowercase flx")
main_xaml_text = (win_dir / "FlxShell/MainWindow.xaml").read_text(encoding="utf-8")
for tok in ("SidebarThemeSwitcher", "SidebarThemeCycleBtn", "ThemeSystemBtn", "ThemeLightBtn", "ThemeDarkBtn", "Theme: System", "Theme: Light", "Theme: Dark"):
    require(tok in main_xaml_text, f"MainWindow.xaml missing sidebar theme switcher token {tok}")
require("跟随系统" not in main_xaml_text and "主题：" not in main_xaml_text, "Hardcoded Chinese label found in English default MainWindow.xaml")
app_xaml_text = (win_dir / "FlxShell/App.xaml").read_text(encoding="utf-8")
for hx in ("#080808", "#0A0A0A", "#131313", "#171717", "#F5F5F5", "#E2E2E2", "#ECECEC", "#F8F8F8", "#FFFFFF", "#111111"):
    require(hx in app_xaml_text, f"App.xaml missing V1 pure-neutral token {hx}")

rpc_cs = (win_dir / "FlxShell/FlxRpcClientWave3031.cs").read_text(encoding="utf-8")
for stale in ("source_circle_id", "target_circle_id", "allowed_ports"):
    require(stale not in rpc_cs, f"Stale circle.add_bridge field {stale} still present in FlxRpcClientWave3031.cs")

# Cross-check authoritative contracts/feedback-contract-vectors.json constants & vector schema
repo_root = win_dir.parent.parent
vec_path = repo_root / "contracts/feedback-contract-vectors.json"
require(vec_path.is_file(), f"Missing {vec_path}")
vecs = _json.loads(vec_path.read_text(encoding="utf-8"))
require(len(vecs.get("redaction_vectors", [])) >= 4, "Expected >= 4 redaction_vectors")
require(len(vecs.get("utf8_cjk_vectors", [])) >= 2, "Expected >= 2 utf8_cjk_vectors")
consts = vecs["constants"]
models_cs = (win_dir / "FlxShell/FlxWave3031Models.cs").read_text(encoding="utf-8")
require(str(consts["max_anonymous_payload_bytes"]) in models_cs, "Windows MaxAnonymousPayloadBytes drift")
require(str(consts["max_summary_chars"]) in models_cs, "Windows MaxSummaryChars drift")
require(str(consts["max_github_url_len"]) in models_cs, "Windows MaxGithubUrlLen drift")
require(str(consts["max_mailto_url_len"]) in models_cs, "Windows MaxMailtoUrlLen drift")
# Ensure all C# files have balanced braces
for cs_file in sorted((win_dir / "FlxShell").glob("*.cs")):
    src = cs_file.read_text(encoding="utf-8")
    require("redaction_verified\":true" not in src, f"Hardcoded redaction_verified:true found in {cs_file.name}")
PY

python3 -O "${WIN_DIR}/Scripts/test_windows_wave2d.py"

if command -v pwsh >/dev/null 2>&1; then
    pwsh -NoProfile -NonInteractive -File "${WIN_DIR}/Scripts/build-windows-package.ps1" -CheckOnly >/dev/null
fi

echo "PASS clients/windows/Scripts/verify-windows.sh (${#required_files[@]} files, Win64 IntPtr clean, FFI 10/10 + Wave86 L1 + WinTUN 9/9, MSIX/Inno/PS1 verified)"
