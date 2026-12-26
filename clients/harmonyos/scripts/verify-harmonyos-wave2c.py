#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Static & contract verification gate for HarmonyOS NEXT Wave 2C (HOS-01..26)."""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
ETS_DIR = ROOT / "entry" / "src" / "main" / "ets"

EMOJI_RE = re.compile(r"[\u2600-\u27BF\U0001F300-\U0001FAFF\U0001F1E6-\U0001F1FF]")
DEPRECATED_TERMS = [
    "尚未配对其他设备",
    "配对新设备",
    "短配对码",
    "去配对",
    "扫码配对",
    "跟随系统",
]


def read(rel: str) -> str:
    return (ETS_DIR / rel).read_text(encoding="utf-8")


def check_braces_balanced(path: pathlib.Path, text: str) -> list[str]:
    """Lexer-aware brace balance check handling comments, strings, templates, and regexes."""
    errors: list[str] = []
    n = len(text)
    i = 0
    depth = 0
    last_sig = ""
    while i < n:
        ch = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        if ch == "/" and nxt == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
            continue
        if ch == "/" and nxt == "*":
            i += 2
            while i + 1 < n and not (text[i] == "*" and text[i + 1] == "/"):
                i += 1
            i += 2
            continue
        if ch in ("'", '"'):
            quote = ch
            i += 1
            while i < n:
                if text[i] == "\\":
                    i += 2
                    continue
                if text[i] == quote:
                    i += 1
                    break
                i += 1
            last_sig = "s"
            continue
        if ch == "`":
            i += 1
            while i < n:
                if text[i] == "\\":
                    i += 2
                    continue
                if text[i] == "`":
                    i += 1
                    break
                if text[i] == "$" and i + 1 < n and text[i + 1] == "{":
                    # Track nested expression inside template literal
                    i += 2
                    tdepth = 1
                    while i < n and tdepth > 0:
                        if text[i] in ("'", '"'):
                            q = text[i]
                            i += 1
                            while i < n:
                                if text[i] == "\\":
                                    i += 2
                                    continue
                                if text[i] == q:
                                    i += 1
                                    break
                                i += 1
                            continue
                        if text[i] == "{":
                            tdepth += 1
                        elif text[i] == "}":
                            tdepth -= 1
                        i += 1
                    continue
                i += 1
            last_sig = "s"
            continue
        if ch == "/" and last_sig in ("", "(", "[", "{", ",", "=", ":", "!", "&", "|", "?", ";", "\n"):
            # Regex literal
            i += 1
            in_class = False
            while i < n and text[i] != "\n":
                if text[i] == "\\":
                    i += 2
                    continue
                if text[i] == "[":
                    in_class = True
                elif text[i] == "]":
                    in_class = False
                elif text[i] == "/" and not in_class:
                    i += 1
                    break
                i += 1
            last_sig = "r"
            continue
        if ch == "{":
            depth += 1
            last_sig = "{"
        elif ch == "}":
            depth -= 1
            if depth < 0:
                errors.append(f"{path.name}: unmatched closing brace")
                break
            last_sig = "}"
        elif not ch.isspace():
            last_sig = ch
        i += 1
    if depth != 0:
        errors.append(f"{path.name}: unbalanced braces (net depth={depth})")
    return errors


def main() -> int:
    errors: list[str] = []
    ets_files = sorted(ETS_DIR.rglob("*.ets"))
    if not ets_files:
        print("FAIL: no .ets files found", file=sys.stderr)
        return 1

    for path in ets_files:
        text = path.read_text(encoding="utf-8")
        lines = text.splitlines()
        if len(lines) > 400:
            errors.append(f"LineCap > 400: {path.relative_to(ROOT)} has {len(lines)} lines")
        if EMOJI_RE.search(text):
            errors.append(f"Emoji forbidden: {path.relative_to(ROOT)}")
        for term in DEPRECATED_TERMS:
            if term in text:
                errors.append(f"Deprecated term '{term}' in {path.relative_to(ROOT)}")
        errors.extend(check_braces_balanced(path, text))

    # HOS-01..26 Contract checks
    wave18 = read("model/FlxWave18Models.ets")
    v1_models = read("model/FlxV1Models.ets")
    chrome = read("pages/FlxThemeChrome.ets")
    empty = read("pages/FlxHomeEmptyPanels.ets")
    nodes = read("pages/FlxNodesPanel.ets")
    rules = read("pages/FlxRulesPanel.ets")
    modals = read("pages/FlxModalsPanel.ets")
    overlays = read("pages/FlxMainOverlays.ets")
    panels = read("pages/FlxV1Panels.ets")
    main_page = read("pages/FlxMainPage.ets")
    tokens = read("theme/FlxThemeTokens.ets")
    module_json = (ROOT / "entry" / "src" / "main" / "module.json5").read_text(encoding="utf-8")

    required_checks = [
        ("HOS-01 4 mobile tabs", "MOBILE_BOTTOM_TABS: ReadonlyArray<FlxV1NavTab> = ['home', 'proxy', 'mesh', 'settings']" in v1_models),
        ("HOS-01 Feedback bubble", "export struct FlxHarmonyFeedbackBubble" in chrome and "FlxHarmonyFeedbackBubble({" in main_page),
        ("HOS-02 Scene 0 caption", "完成任意一项配置后，首页将自动切换为实时网络总览" in empty),
        ("HOS-03 Top-right + menu", "showPlusMenu" in chrome and "扫一扫" in chrome),
        ("HOS-04 3 routing modes", "'rule' | 'global' | 'direct'" in wave18 and "['rule', 'global', 'direct']" in wave18),
        ("HOS-05 3 node strategies", "FlxNodeStrategy = 'fastest' | 'failover' | 'random'" in wave18),
        ("HOS-08 Nodes anchored menus", ".bindMenu([" in nodes and "(scopes.indexOf" not in nodes),
        ("HOS-09 AddUniversal modal", "export struct FlxAddUniversalModal" in modals),
        ("HOS-10 Unified QR modal + 42vp torch", "export struct FlxQrScannerModal" in modals and ".width(42).height(42)" in modals),
        ("HOS-11 Rules no blind cycling", "export struct FlxRulesPanel" in rules and "newConditionType" not in rules and "兜底规则" in rules),
        ("HOS-12 RuleDB modal renders remoteRuleSets", "export struct FlxRuleDbModal" in modals and "ForEach(this.remoteRuleSets" in modals),
        ("HOS-14/15 DeviceEdit modal + Subnet closed loop", "export struct FlxDeviceEditModal" in modals and "onOpenSelfSubnetEdit" in overlays),
        ("HOS-16 Phone Settings push list", "phoneSubpageOpen" in panels and "PanDirection.Right" in panels),
        ("HOS-17 30-lang selector + LoadingProgress", "HARMONY_LANGUAGE_OPTIONS" in panels and "LoadingProgress()" in panels),
        ("HOS-18 Feedback thank-you + links", "感谢你的反馈" in panels and "PhotoViewPicker" in panels),
        ("HOS-22 RTL Direction.Rtl", "Direction.Rtl : Direction.Ltr" in main_page),
        ("HOS-24 2in1 PC Tray Popover model", "export function buildPcTrayPopoverModel" in v1_models and "buildPcTrayPopoverModel(" in overlays),
        ("HOS-26 Real RPC client & V1 wiring", "new FlxHarmonyRpcClient(" in main_page and "new FlxHarmonyRpcV1(" in main_page),
        ("Light Mode refined palette", "#F3F3F5" in tokens and "#FAFAFB" in tokens and "#EFEFF1" in tokens),
        ("Responsive 3-tier breakpoints (<600 / 600..899 / >=900)", "export function resolveHarmonyFormFactor(" in v1_models and "widthVp >= 900" in v1_models and "widthVp >= 600" in v1_models),
        ("Responsive live windowSizeChange + onAreaChange", "windowSizeChange" in main_page and "onAreaChange" in main_page),
        ("Responsive tri-fold foldDisplayModeChange + avoidAreaChange + module window modes", "foldDisplayModeChange" in main_page and "avoidAreaChange" in main_page and '"fullscreen"' in module_json and '"split"' in module_json and '"floating"' in module_json),
        ("Responsive 820vp Expanded stage + 468vp centered modals + 168/72 sidebar", "820" in v1_models and "468" in overlays and "sidebarWidthVp: number = 168" in chrome),
    ]

    for label, ok in required_checks:
        if not ok:
            errors.append(f"Contract check failed: {label}")

    if errors:
        for e in errors:
            print(f"FAIL: {e}", file=sys.stderr)
        return 1

    print(f"PASS: HarmonyOS Wave 2C verified ({len(ets_files)} .ets files, {len(required_checks)}/{len(required_checks)} contracts, 0 emoji, 0 deprecated terms)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
