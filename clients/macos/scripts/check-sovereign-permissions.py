#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Wave 44 `sovereign.permissions.v1` static gate for macOS client.

Zero external dependencies (Python 3 stdlib only), zero bare `assert` (safe under `python3 -O`).
Usage:
  python3 -O clients/macos/scripts/check-sovereign-permissions.py --selftest --check
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tempfile
from pathlib import Path
from typing import List, Sequence, Tuple

sys.dont_write_bytecode = True

LOCALES: Tuple[str, ...] = ("en", "zh-Hans", "zh-Hant", "ja", "de", "ar")

GLOBAL_FORBIDDEN_APIS: Tuple[Tuple[str, re.Pattern[str]], ...] = (
    ("AXIsProcessTrustedWithOptions", re.compile(r"\bAXIsProcessTrustedWithOptions\b")),
    ("kAXTrustedCheckOptionPrompt", re.compile(r"\bkAXTrustedCheckOptionPrompt\b")),
    ("addGlobalMonitorForEvents", re.compile(r"\baddGlobalMonitorForEvents\b")),
    ("CGEventTapCreate", re.compile(r"\bCGEvent(?:\.tapCreate|TapCreate)\b")),
    ("SCShareableContent", re.compile(r"\bSCShareableContent\b")),
    ("AVAudioEngine", re.compile(r"\bAVAudioEngine\b")),
    ("requestAuthorization", re.compile(r"\.requestAuthorization\s*\(")),
    ("SMLoginItemSetEnabled", re.compile(r"\bSMLoginItemSetEnabled\b")),
    ("CGRequestScreenCaptureAccess", re.compile(r"\bCGRequestScreenCaptureAccess\b")),
    ("CGRequestListenEventAccess", re.compile(r"\bCGRequestListenEventAccess\b")),
)

STARTUP_FILES: Tuple[str, ...] = (
    "Sources/FlxMacApp/FlxMacApp.swift",
    "Sources/FlxMacApp/StartupBenchmark.swift",
    "Sources/FlxMacApp/MainControlWindow.swift",
    "Sources/FlxClientCore/AppViewModel.swift",
    "Sources/FlxClientCore/AppViewModel+Wave56.swift",
    "Sources/FlxClientCore/SovereignPrefsStore.swift",
    "Sources/FlxClientCore/SystemNetworkWakeObserver.swift",
)

APPEAR_HOOK_RE = re.compile(r"\.(flxOnAppear|onAppear|task)\b")

STARTUP_FORBIDDEN_APIS: Tuple[Tuple[str, re.Pattern[str]], ...] = (
    ("AVCaptureDevice.requestAccess", re.compile(r"\bAVCaptureDevice\.requestAccess\b")),
    ("SMAppService.mainApp.register", re.compile(r"\bSMAppService\.mainApp\.register\b")),
    ("NEVPNManager", re.compile(r"\bNEVPNManager\b")),
    ("NETunnelProviderManager", re.compile(r"\bNETunnelProviderManager\b")),
    ("NSWorkspace.shared.open", re.compile(r"\bNSWorkspace\.shared\.open\b")),
)

ALLOWED_DEEP_LINKS = {
    "x-apple.systempreferences:com.apple.Network-Settings.extension",
    "x-apple.systempreferences:com.apple.preference.network",
    "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork",
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera",
    "x-apple.systempreferences:com.apple.preference.security?Privacy",
    "x-apple.systempreferences:com.apple.preference.security?Firewall",
    "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
    "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
    "x-apple.systempreferences:com.apple.preference.notifications",
}

DEEP_LINK_LITERAL_RE = re.compile(r'"(x-apple\.systempreferences:[^"]+)"')
TARGET_LITERAL_RE = re.compile(r'"(com\.apple\.[A-Za-z0-9._?=-]+)"')

FORBIDDEN_JARGON_TOKENS: Tuple[str, ...] = (
    "tcc",
    "utun",
    "smappservice",
    "nepackettunnelprovider",
    "cgeventtap",
    "axisprocesstrusted",
    "avcapturedevice",
    "unusernotificationcenter",
    "nwbrowser",
    "syscall",
    "entitlement",
    "句柄",
    "clash",
    "mihomo",
    "shadowrocket",
    "surge",
    "sing-box",
    "singbox",
    "v2ray",
)


def strip_comments(source: str) -> str:
    """Remove // and /* */ comments while preserving line numbers."""
    out: List[str] = []
    i = 0
    n = len(source)
    in_string = False
    while i < n:
        ch = source[i]
        if in_string:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(source[i + 1])
                i += 2
                continue
            if ch == '"':
                in_string = False
            i += 1
            continue
        if ch == '"':
            in_string = True
            out.append(ch)
            i += 1
            continue
        if ch == "/" and i + 1 < n and source[i + 1] == "/":
            while i < n and source[i] != "\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and source[i + 1] == "*":
            i += 2
            while i + 1 < n and not (source[i] == "*" and source[i + 1] == "/"):
                if source[i] == "\n":
                    out.append("\n")
                i += 1
            i += 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _extract_balanced(text: str, start: int, open_ch: str, close_ch: str) -> Tuple[str, int]:
    """Return balanced delimiter span starting at `start` and index immediately after closing char."""
    depth = 0
    i = start
    n = len(text)
    in_string = False
    while i < n:
        ch = text[i]
        if in_string:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_string = False
            i += 1
            continue
        if ch == '"':
            in_string = True
            i += 1
            continue
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return text[start : i + 1], i + 1
        i += 1
    return text[start:], n


def _check_qr_appear_hooks(qr_text: str) -> List[str]:
    errs: List[str] = []
    n = len(qr_text)
    for match in APPEAR_HOOK_RE.finditer(qr_text):
        hook = f".{match.group(1)}"
        pos = match.end()
        while pos < n and qr_text[pos].isspace():
            pos += 1
        if pos < n and qr_text[pos] == "(":
            arg_span, pos = _extract_balanced(qr_text, pos, "(", ")")
            if "AVCaptureDevice.requestAccess" in arg_span:
                errs.append(
                    f"[PrePrompt] QrCameraCaptureView.swift must not call AVCaptureDevice.requestAccess in {hook}"
                )
                continue
            while pos < n and qr_text[pos].isspace():
                pos += 1
        if pos < n and qr_text[pos] == "{":
            body_span, _ = _extract_balanced(qr_text, pos, "{", "}")
            if "AVCaptureDevice.requestAccess" in body_span:
                errs.append(
                    f"[PrePrompt] QrCameraCaptureView.swift must not call AVCaptureDevice.requestAccess in {hook}"
                )
    return errs


def check_swift_sources(macos_dir: Path) -> List[str]:
    errors: List[str] = []
    sources_dir = macos_dir / "Sources"
    if not sources_dir.is_dir():
        return [f"Missing macOS Sources directory: {sources_dir}"]

    for rel_startup in STARTUP_FILES:
        if not (macos_dir / rel_startup).is_file():
            errors.append(f"[ColdStart] Missing required startup file: {rel_startup}")

    swift_files = sorted(sources_dir.rglob("*.swift"))
    if not swift_files:
        return [f"No Swift files found under {sources_dir}"]

    for path in swift_files:
        rel = path.relative_to(macos_dir).as_posix()
        raw = path.read_text(encoding="utf-8")
        cleaned = strip_comments(raw)
        lines = cleaned.splitlines()

        for lineno, line in enumerate(lines, start=1):
            for api_name, pattern in GLOBAL_FORBIDDEN_APIS:
                if pattern.search(line):
                    errors.append(f"[TCC-Global] Forbidden API '{api_name}' in {rel}:{lineno}")

            for match in DEEP_LINK_LITERAL_RE.finditer(line):
                link = match.group(1)
                if link not in ALLOWED_DEEP_LINKS:
                    errors.append(f"[DeepLink] Unlisted System Settings deep link '{link}' in {rel}:{lineno}")

            if rel == "Sources/FlxClientCore/FlxPermissionCenter.swift":
                for match in TARGET_LITERAL_RE.finditer(line):
                    full = f"x-apple.systempreferences:{match.group(1)}"
                    if full not in ALLOWED_DEEP_LINKS:
                        errors.append(f"[DeepLink] Unlisted System Settings target '{full}' in {rel}:{lineno}")

        if rel in STARTUP_FILES:
            for lineno, line in enumerate(lines, start=1):
                for api_name, pattern in STARTUP_FORBIDDEN_APIS:
                    if pattern.search(line):
                        errors.append(f"[ColdStart] Forbidden startup API '{api_name}' in {rel}:{lineno}")

    app_file = macos_dir / "Sources/FlxMacApp/FlxMacApp.swift"
    if app_file.is_file():
        app_text = strip_comments(app_file.read_text(encoding="utf-8"))
        if "startPermissionCenter(" not in app_text:
            errors.append("[Wiring] FlxMacApp.swift must call startPermissionCenter() for read-only preflight")
        if "stopPermissionCenter(" not in app_text:
            errors.append("[Wiring] FlxMacApp.swift must call stopPermissionCenter() on termination")
    else:
        errors.append("[Wiring] Missing required file: Sources/FlxMacApp/FlxMacApp.swift")

    settings_file = macos_dir / "Sources/FlxMacApp/SettingsView.swift"
    if settings_file.is_file():
        settings_text = strip_comments(settings_file.read_text(encoding="utf-8"))
        if "FlxPermissionsUI.settingsSection(" not in settings_text:
            errors.append("[Wiring] SettingsView.swift must embed FlxPermissionsUI.settingsSection")
    else:
        errors.append("[Wiring] Missing required file: Sources/FlxMacApp/SettingsView.swift")

    main_win_file = macos_dir / "Sources/FlxMacApp/MainControlWindow.swift"
    if main_win_file.is_file():
        main_win_text = strip_comments(main_win_file.read_text(encoding="utf-8"))
        if "FlxPermissionsUI.prePromptSheet(" not in main_win_text:
            errors.append("[Wiring] MainControlWindow.swift must attach FlxPermissionsUI.prePromptSheet")
    else:
        errors.append("[Wiring] Missing required file: Sources/FlxMacApp/MainControlWindow.swift")

    qr_file = macos_dir / "Sources/FlxMacApp/QrCameraCaptureView.swift"
    if qr_file.is_file():
        qr_text = strip_comments(qr_file.read_text(encoding="utf-8"))
        errors.extend(_check_qr_appear_hooks(qr_text))
    else:
        errors.append("[PrePrompt] Missing required file: Sources/FlxMacApp/QrCameraCaptureView.swift")

    return errors


def check_copy_catalog(macos_dir: Path) -> List[str]:
    errors: List[str] = []
    copy_path = macos_dir / "scripts/ui-copy-6locales.json"
    if not copy_path.is_file():
        return [f"[Copy] Missing {copy_path}"]

    data = json.loads(copy_path.read_text(encoding="utf-8"))
    entries = data.get("entries", {})
    perm_keys = sorted(k for k in entries.keys() if k.startswith("perm."))
    if len(perm_keys) < 20:
        errors.append(f"[Copy] Expected >= 20 perm.* keys in ui-copy-6locales.json, found {len(perm_keys)}")

    for key in perm_keys:
        row = entries[key]
        for loc in LOCALES:
            val = row.get(loc)
            if not isinstance(val, str) or not val.strip():
                errors.append(f"[Copy] Missing or empty '{loc}' copy for key '{key}'")
                continue
            low = val.lower()
            for tok in FORBIDDEN_JARGON_TOKENS:
                if tok in low:
                    errors.append(f"[Jargon] Forbidden token '{tok}' in {loc}[{key}] = '{val}'")
            for ch in val:
                cp = ord(ch)
                if 0x1F300 <= cp <= 0x1FAFF or 0x2600 <= cp <= 0x27BF or 0x1F1E6 <= cp <= 0x1F1FF or cp == 0xFE0F:
                    errors.append(f"[Emoji] Forbidden emoji U+{cp:04X} in {loc}[{key}]")
                    break
    return errors


def run_check(macos_dir: Path) -> List[str]:
    return check_swift_sources(macos_dir) + check_copy_catalog(macos_dir)


def run_selftest() -> List[str]:
    failures: List[str] = []

    def make_minimal_tree(root: Path) -> None:
        (root / "Sources/FlxMacApp").mkdir(parents=True, exist_ok=True)
        (root / "Sources/FlxClientCore").mkdir(parents=True, exist_ok=True)
        (root / "scripts").mkdir(parents=True, exist_ok=True)
        for rel_startup in STARTUP_FILES:
            p = root / rel_startup
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text("// ok\n", encoding="utf-8")
        (root / "Sources/FlxMacApp/FlxMacApp.swift").write_text(
            "func boot() { startPermissionCenter(); stopPermissionCenter() }\n", encoding="utf-8"
        )
        (root / "Sources/FlxMacApp/SettingsView.swift").write_text(
            "let _ = FlxPermissionsUI.settingsSection()\n", encoding="utf-8"
        )
        (root / "Sources/FlxMacApp/MainControlWindow.swift").write_text(
            "let _ = FlxPermissionsUI.prePromptSheet()\n", encoding="utf-8"
        )
        (root / "Sources/FlxMacApp/QrCameraCaptureView.swift").write_text(
            "func render() { }.flxOnAppear { _ = AVCaptureDevice.authorizationStatus(for: .video) }\n",
            encoding="utf-8",
        )
        entries = {
            f"perm.sample_{i}": {loc: f"Human text {i} {loc}" for loc in LOCALES}
            for i in range(20)
        }
        (root / "scripts/ui-copy-6locales.json").write_text(
            json.dumps({"locales": list(LOCALES), "entries": entries}), encoding="utf-8"
        )

    # 1. Baseline minimal tree must pass
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        make_minimal_tree(root)
        errs = run_check(root)
        if errs:
            failures.append(f"Selftest baseline failed unexpectedly: {errs}")

    # 2. Negative mutation tests
    mutations: Sequence[Tuple[str, str, str]] = (
        ("AXPrompt", "Sources/FlxClientCore/Bad.swift", "let _ = AXIsProcessTrustedWithOptions(nil)\n"),
        ("GlobalMonitor", "Sources/FlxMacApp/Bad.swift", "let _ = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { _ in }\n"),
        ("StartupRegister", "Sources/FlxMacApp/FlxMacApp.swift", "func boot() { startPermissionCenter(); stopPermissionCenter(); try? SMAppService.mainApp.register() }\n"),
        ("StartupPrefsOpen", "Sources/FlxClientCore/SovereignPrefsStore.swift", "let _ = NSWorkspace.shared.open(URL(fileURLWithPath: \"/\"))\n"),
        ("StartupWave56VPN", "Sources/FlxClientCore/AppViewModel+Wave56.swift", "let _ = NEVPNManager.shared()\n"),
        ("QrOnAppear", "Sources/FlxMacApp/QrCameraCaptureView.swift", "func render() { }.onAppear { AVCaptureDevice.requestAccess(for: .video) { _ in } }\n"),
        ("QrTask", "Sources/FlxMacApp/QrCameraCaptureView.swift", "func render() { }.task(id: 1) { _ = await AVCaptureDevice.requestAccess(for: .video) }\n"),
        ("BadDeepLink", "Sources/FlxClientCore/Bad.swift", 'let u = "x-apple.systempreferences:com.evil.pane"\n'),
    )
    for label, rel, content in mutations:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            make_minimal_tree(root)
            (root / rel).write_text(content, encoding="utf-8")
            errs = run_check(root)
            if not errs:
                failures.append(f"Selftest mutation '{label}' was NOT caught")

    # 2b. Missing critical / startup file fail-closed tests
    for missing_rel in (
        "Sources/FlxMacApp/SettingsView.swift",
        "Sources/FlxMacApp/QrCameraCaptureView.swift",
        "Sources/FlxClientCore/SovereignPrefsStore.swift",
    ):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            make_minimal_tree(root)
            (root / missing_rel).unlink()
            errs = run_check(root)
            if not errs:
                failures.append(f"Selftest missing file '{missing_rel}' was NOT caught")

    # 3. Jargon copy mutation
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        make_minimal_tree(root)
        copy_file = root / "scripts/ui-copy-6locales.json"
        obj = json.loads(copy_file.read_text(encoding="utf-8"))
        obj["entries"]["perm.sample_0"]["zh-Hans"] = "请开启 TCC 与 utun 句柄"
        copy_file.write_text(json.dumps(obj, ensure_ascii=False), encoding="utf-8")
        errs = run_check(root)
        if not any("[Jargon]" in e for e in errs):
            failures.append("Selftest jargon mutation was NOT caught")

    return failures


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description="Wave 44 sovereign.permissions.v1 static gate")
    parser.add_argument("--check", action="store_true", help="Run static gate against clients/macos")
    parser.add_argument("--selftest", action="store_true", help="Run negative mutation self-tests")
    parser.add_argument("--macos-dir", type=Path, default=Path(__file__).resolve().parent.parent)
    args = parser.parse_args(argv)

    run_both = (not args.check and not args.selftest)
    if args.selftest or run_both:
        st_failures = run_selftest()
        if st_failures:
            for item in st_failures:
                print(f"FAIL [selftest]: {item}", file=sys.stderr)
            return 1
        print("PASS sovereign.permissions.v1 static gate selftest (13/13 checks)")

    if args.check or run_both:
        errs = run_check(args.macos_dir)
        if errs:
            print(f"FAIL sovereign.permissions.v1 gate ({len(errs)} violation(s)):", file=sys.stderr)
            for item in errs[:30]:
                print(f"  - {item}", file=sys.stderr)
            return 1
        print("PASS sovereign.permissions.v1 static gate (0 implicit TCC prompts, 0 jargon, deep-link allowlist verified)")

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
