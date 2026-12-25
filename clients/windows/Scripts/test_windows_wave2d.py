#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Comprehensive Wave 2D Windows WinUI 3 V1 parity & zero-dead-handler verification (WIN-01..21)."""

from __future__ import annotations

import pathlib
import re
import sys
import xml.etree.ElementTree as ET

WIN_DIR = pathlib.Path(__file__).resolve().parents[1]
SHELL_DIR = WIN_DIR / "FlxShell"


def require(cond: bool, msg: str) -> None:
    if not cond:
        raise SystemExit(f"FAIL [Windows Wave2D]: {msg}")


def run_all() -> None:
    # 1. All new Wave 2D C# files exist, <= 400 lines, balanced braces, registered in FlxWindows.csproj
    csproj = (SHELL_DIR / "FlxWindows.csproj").read_text(encoding="utf-8")
    new_cs = [
        "FlxDynamicI18n.cs",
        "FlxV1DesktopState.cs",
        "FlxWindowsV1Views.cs",
        "FlxWinUiModalHost.cs",
    ]
    for name in new_cs:
        p = SHELL_DIR / name
        require(p.is_file(), f"Missing {name}")
        require(f'Include="{name}"' in csproj, f"{name} not registered in FlxWindows.csproj")

    _CS_TOKEN_RE = re.compile(
        r'//[^\n]*|/\*.*?\*/|@"(?:""|[^"])*"|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'',
        re.S,
    )

    def _strip_cs_literals(src: str) -> str:
        return _CS_TOKEN_RE.sub("", src)

    cs_files = sorted(SHELL_DIR.glob("*.cs"))
    cs_blob = ""
    for f in cs_files:
        text = f.read_text(encoding="utf-8")
        lines = text.splitlines()
        require(len(lines) <= 400, f"{f.name} has {len(lines)} lines (> 400)")
        stripped = _strip_cs_literals(text)
        require(stripped.count("{") == stripped.count("}"), f"Unbalanced braces in {f.name}")
        for dep in ("尚未配对其他设备", "配对新设备", "短配对码", "去配对", "扫码配对", "跟随系统"):
            require(dep not in text, f"Deprecated term {dep!r} in {f.name}")
        cs_blob += "\n" + text

    # 2. MainWindow.xaml well-formedness, <= 400 lines, ZERO dead XAML event handlers (WIN-01, WIN-21)
    xaml_path = SHELL_DIR / "MainWindow.xaml"
    xaml_text = xaml_path.read_text(encoding="utf-8")
    require(len(xaml_text.splitlines()) <= 400, "MainWindow.xaml exceeds 400 lines")
    root = ET.fromstring(xaml_text)
    code_behind = (SHELL_DIR / "MainWindow.xaml.cs").read_text(encoding="utf-8")
    require("public sealed partial class MainWindow : Window" in code_behind, "MainWindow.xaml.cs must declare partial class MainWindow : Window")

    handlers = set(re.findall(r'\b(?:Click|SelectionChanged|DoubleTapped)="([A-Za-z0-9_]+)"', xaml_text))
    require(len(handlers) >= 20, f"Expected >= 20 wired XAML handlers, got {len(handlers)}")
    for h in sorted(handlers):
        require(f"void {h}(" in code_behind, f"Dead XAML handler '{h}' missing in MainWindow.xaml.cs")

    # 3. Verify WIN-02..WIN-21 tokens & closed loops across FlxShell
    required_tokens = [
        # WIN-02, WIN-03: Scene 0/1/2/5 + 3 modes + 3 strategies + Topology + Degraded Wintun
        'Direct = "direct"', "FlxNodeStrategies", "Failover", "Random",
        "Scene0WelcomePanel", "HomeStagePanel", "DegradedTunBanner", "TopologyCanvasBorder",
        "开始使用 flx", "完成任意一项配置后，首页将自动切换为实时网络总览",
        "当前不经过 flx 代理，全部流量直接连接", "暂用系统代理", "一键授权",
        # WIN-04: Tray Scene 0 & Active parity
        "BuildPopoverModel", "OpensInMainWindow: true", "尚未连接其他设备", "mode_direct",
        # WIN-05..08: Proxy Nodes/Subs/Rules/RuleDB/AddUniversal/QR Scanner
        "ProxyStagePanel", "ShowAddUniversalDialogAsync", "DetectUniversalKind", "AddUniversal",
        "ShowDesktopQrScannerDialogAsync", "MediaCapture", "摄像头扫码", "框选屏幕二维码", "切换镜头", "选择图片",
        "CreateRuleGroup", "rules.group_upsert", "rules.fallback_set",
        # WIN-09..11, WIN-19, WIN-20: Mesh, mgo Pair, SAS, Subnet Help -> Device Edit, Delete confirm
        "MeshStagePanel", "ShowPairDeviceDialogAsync", 'ActiveTab: "connect"',
        "配对链接", "配对短码", "附近的设备", "6 位安全核对码", "允许本次", "始终信任",
        "连接帮助", "去开启本机共享", "OpenSubnetEditFromHelp", "ShowDeviceEditDialogAsync",
        "共享所在物理内网", "确认删除设备", "mesh.nearby_discover", "mesh.pair.request", "mesh.pair.resolve",
        # WIN-12..18: 6-tab Settings, 30-lang + ProgressRing, Feedback, Logo-free Toast, RTL FlowDirection
        "LanguageSelectorBox", "LanguageLoadingRing", "ShowFeedbackDialogAsync",
        "ToastOverlayBorder", "HasLogo: false", "FlowDirection.RightToLeft", "FlxDynamicI18n.Translate",
        "SidebarResizer", "OnSidebarResizerDoubleTapped", "LaunchAtLogin", "SilentToTray",
    ]
    combined = xaml_text + "\n" + cs_blob
    for tok in required_tokens:
        require(tok in combined, f"Missing Wave 2D Windows token: {tok}")

    # Verify PathIcons on all 5 sidebar nav buttons + collapse button
    path_icons = root.findall(".//{http://schemas.microsoft.com/winfx/2006/xaml/presentation}PathIcon")
    require(len(path_icons) >= 10, f"Expected >= 10 monochrome PathIcons in MainWindow.xaml, got {len(path_icons)}")

    print(f"PASS Windows Wave 2D full V1 parity verification ({len(cs_files)} C# files, {len(handlers)} wired XAML handlers, {len(path_icons)} PathIcons, WIN-01..21 clean)")


if __name__ == "__main__":
    run_all()
