#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Automated platform shells & packaging verification gate for flx Wave 3.

Zero external dependencies (Python 3 standard library only).
Usage:
  python3 packaging/scripts/verify-platform-shells.py --check
  python3 packaging/scripts/verify-platform-shells.py --selftest
"""

from __future__ import annotations

import argparse, json, re, shutil, subprocess, sys, tempfile
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Dict, Iterable, List, Set

sys.dont_write_bytecode = True

from check_brand_lowercase import BRAND_SELFTEST_MUTATIONS, check_lowercase_brand, copy_brand_subset

MAX_LINES = 400
OWNED_ROOTS = ("packaging", "clients/ios", "clients/android", "clients/harmonyos", "clients/tv", "clients/windows", "clients/linux")
ANDROID_ALLOWED_PERMISSIONS = {
    "android.permission.INTERNET", "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_SPECIAL_USE", "android.permission.RECEIVE_BOOT_COMPLETED",
    "android.permission.POST_NOTIFICATIONS", "android.permission.CAMERA",
}
ALLOWED_SYSTEMD_CAPS = {"CAP_NET_ADMIN", "CAP_NET_BIND_SERVICE"}
REQUIRED_THEME_IDS = ("system", "light", "dark")
FORBIDDEN_LEGACY_HEXES = ("#111316", "#2F6FEB", "#58A6FF")
PURE_NEUTRAL_KEYS = (
    "bgOuter", "bgCanvas", "bgSidebar", "bgSidebarActive", "bgElevated", "bgSubtle",
    "bgRaised", "bgSegActive", "textPrimary", "textSecondary", "accent", "accentContrast",
)
TOKEN_KEYS_TO_MATCH = (
    "bgOuter", "bgCanvas", "bgSidebar", "bgSidebarActive", "bgElevated", "bgSubtle",
    "bgSegActive", "textPrimary", "textSecondary", "accent", "accentContrast",
    "statusSuccess", "statusDanger", "statusAmber",
)

FFI_BRIDGE_FILES = (
    "clients/ios/Sources/FlxIosCore/FlxCoreFfiBridge.swift",
    "clients/android/app/src/main/java/dev/flx/android/ffi/FlxNativeBridge.kt",
    "clients/android/app/src/main/cpp/flx_jni.c",
    "clients/harmonyos/entry/src/main/ets/ffi/FlxNativeNapi.d.ts",
    "clients/harmonyos/entry/src/main/cpp/flx_ohos_napi.c",
    "clients/windows/FlxService/FlxCoreNative.cs",
)

SWIFT_CFLXCORE_IMPORTERS = (
    "clients/ios/Sources/FlxIosCore/FlxCoreFfiBridge.swift",
    "clients/tv/tvos/FlxTvPacketTunnelProvider.swift",
)

THEME_FILES = (
    "clients/ios/Sources/FlxIosCore/FlxThemeTokens.swift",
    "clients/android/app/src/main/java/dev/flx/android/ui/FlxTokens.kt",
    "clients/android/app/src/main/java/dev/flx/android/ui/FlxPalette.java",
    "clients/harmonyos/entry/src/main/ets/theme/FlxThemeTokens.ets",
    "clients/windows/FlxShell/FlxThemeTokens.cs",
    "clients/linux/gtk4/flx_panel.py",
)

COPYLEFT_DECL_RE = re.compile(
    r"(SPDX-License-Identifier|PKG_LICENSE|license[s]?)\s*[:=]\s*['\"]?[^\n]*\b"
    + r"(A?" + r"GPL|L" + r"GPL|SS" + r"PL)\b",
    re.IGNORECASE,
)

C_QUOTED_INCLUDE_RE = re.compile(r'^\s*#\s*include\s+"([^"]+)"', re.MULTILINE)
SWIFT_SILGEN_FLX_RE = re.compile(r'@_silgen_name\s*\(\s*"flx_')
CSHARP_TOINT32_RE = re.compile(r"\.ToInt32\s*\(\s*\)")


def is_emoji_char(ch: str) -> bool:
    cp = ord(ch)
    return 0x1F300 <= cp <= 0x1FAFF or 0x2600 <= cp <= 0x27BF or 0x1F1E6 <= cp <= 0x1F1FF


def iter_owned_files(repo_root: Path) -> Iterable[Path]:
    for rel in OWNED_ROOTS:
        base = repo_root / rel
        if not base.exists():
            continue
        for path in sorted(base.rglob("*")):
            if path.is_file() and not {".git", "__pycache__", ".build"}.intersection(path.parts):
                yield path


def check_zero_emoji(repo_root: Path) -> List[str]:
    errors: List[str] = []
    for path in iter_owned_files(repo_root):
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        for lineno, line in enumerate(text.splitlines(), start=1):
            for ch in line:
                if is_emoji_char(ch):
                    errors.append(f"[Gate 1 Emoji] {path.relative_to(repo_root)}:{lineno} contains U+{ord(ch):04X}")
                    break
    return errors


def check_android_permissions(repo_root: Path) -> List[str]:
    manifest = repo_root / "clients/android/app/src/main/AndroidManifest.xml"
    if not manifest.exists():
        return ["[Gate 2 Android] Missing AndroidManifest.xml"]
    root = ET.parse(manifest).getroot()
    android_ns = "{http://schemas.android.com/apk/res/android}"
    found: Set[str] = set()
    errors: List[str] = []
    for elem in root.findall("uses-permission"):
        name = elem.attrib.get(f"{android_ns}name", "")
        if not name:
            continue
        found.add(name)
        if name not in ANDROID_ALLOWED_PERMISSIONS:
            errors.append(f"[Gate 2 Android] Forbidden permission in AndroidManifest.xml: {name}")
    if "android.permission.INTERNET" not in found:
        errors.append("[Gate 2 Android] Missing mandatory android.permission.INTERNET")
    return errors


def check_linux_systemd(repo_root: Path) -> List[str]:
    unit = repo_root / "clients/linux/systemd/flx-daemon.service"
    if not unit.exists():
        return ["[Gate 3 systemd] Missing clients/linux/systemd/flx-daemon.service"]
    kv: Dict[str, str] = {}
    for raw in unit.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or line.startswith("["):
            continue
        if "=" in line:
            k, v = line.split("=", 1)
            kv[k.strip()] = v.strip()

    errors: List[str] = []
    if kv.get("NoNewPrivileges") != "true":
        errors.append("[Gate 3 systemd] NoNewPrivileges=true is required")
    if kv.get("ProtectSystem") != "strict":
        errors.append("[Gate 3 systemd] ProtectSystem=strict is required")
    if kv.get("RuntimeDirectoryMode") != "0700":
        errors.append("[Gate 3 systemd] RuntimeDirectoryMode=0700 is required")
    caps_raw = kv.get("CapabilityBoundingSet", "")
    caps = {c for c in caps_raw.split() if c}
    if not caps or not caps.issubset(ALLOWED_SYSTEMD_CAPS):
        errors.append(f"[Gate 3 systemd] CapabilityBoundingSet={caps_raw!r} exceeds {sorted(ALLOWED_SYSTEMD_CAPS)}")
    if kv.get("User") in (None, "", "root"):
        errors.append("[Gate 3 systemd] Service must run as non-root User")
    return errors


def extract_ffi_symbols(header_path: Path) -> List[str]:
    text = header_path.read_text(encoding="utf-8")
    pattern = re.compile(r"FLX_API\s+[\w\s\*]+?\b(flx_[a-z0-9_]+)\s*\(", re.MULTILINE)
    return sorted(set(pattern.findall(text)))


def check_ffi_and_licenses(repo_root: Path) -> List[str]:
    header = repo_root / "packaging/ffi/flx_core.h"
    if not header.exists():
        return ["[Gate 4 FFI] Missing packaging/ffi/flx_core.h"]
    errors: List[str] = []
    header_text = header.read_text(encoding="utf-8")
    if "SPDX-License-Identifier: Apache-2.0" not in header_text:
        errors.append("[Gate 4 FFI] packaging/ffi/flx_core.h missing Apache-2.0 SPDX header")
    if "typedef intptr_t flx_tun_handle_t;" not in header_text:
        errors.append("[Gate 4 FFI] flx_core.h must define pointer-safe flx_tun_handle_t (intptr_t)")

    symbols = extract_ffi_symbols(header)
    if len(symbols) < 7:
        errors.append(f"[Gate 4 FFI] Expected >= 7 FLX_API symbols in flx_core.h, found {symbols}")
        return errors

    for rel in FFI_BRIDGE_FILES:
        path = repo_root / rel
        if not path.exists():
            errors.append(f"[Gate 4 FFI] Missing bridge file: {rel}")
            continue
        content = path.read_text(encoding="utf-8")
        for sym in symbols:
            if sym not in content:
                errors.append(f"[Gate 4 FFI] Symbol '{sym}' missing in {rel}")

    for rel in SWIFT_CFLXCORE_IMPORTERS:
        path = repo_root / rel
        if not path.exists() or "import CFlxCore" not in path.read_text(encoding="utf-8"):
            errors.append(f"[Gate 4 ABI] {rel} must import Clang module CFlxCore")

    for path in iter_owned_files(repo_root):
        try:
            content = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        rel_str = str(path.relative_to(repo_root))
        if COPYLEFT_DECL_RE.search(content):
            errors.append(f"[Gate 4 License] Disallowed copyleft declaration in {rel_str}")
        if path.suffix in (".c", ".h"):
            for inc in C_QUOTED_INCLUDE_RE.findall(content):
                target = (path.parent / inc).resolve()
                if not target.is_file():
                    errors.append(f"[Gate 4 Include] Broken relative #include \"{inc}\" in {rel_str}")
        if path.suffix == ".swift" and SWIFT_SILGEN_FLX_RE.search(content):
            errors.append(f"[Gate 4 SwiftABI] Forbidden @_silgen_name(\"flx_*\") in {rel_str}; use import CFlxCore")
        if path.suffix == ".cs" and CSHARP_TOINT32_RE.search(content):
            errors.append(f"[Gate 4 Win64ABI] Forbidden .ToInt32() handle truncation in {rel_str}; pass IntPtr")
    return errors


def _is_pure_neutral_hex(val: str) -> bool:
    s = val.lstrip("#")
    return len(s) == 6 and s[0:2].upper() == s[2:4].upper() == s[4:6].upper()


def check_theme_tokens(repo_root: Path) -> List[str]:
    tokens_file = repo_root / "design/tokens/tokens.json"
    if not tokens_file.exists():
        return ["[Gate 5 Theme] Missing design/tokens/tokens.json"]
    doc = json.loads(tokens_file.read_text(encoding="utf-8"))
    colors = doc["shared"]["color"]
    errors: List[str] = []
    if tuple(doc["meta"].get("themeModes", [])) != REQUIRED_THEME_IDS:
        errors.append(f"[Gate 5 Theme] tokens.json themeModes must be {REQUIRED_THEME_IDS}")
    for mode in ("light", "dark"):
        for key in PURE_NEUTRAL_KEYS:
            val = colors[mode].get(key, "")
            if not _is_pure_neutral_hex(val):
                errors.append(f"[Gate 5 Theme] {mode}.{key} ({val}) violates pure-neutral R===G===B")
        if colors[mode].get("shadowCard") != "none":
            errors.append(f"[Gate 5 Theme] {mode}.shadowCard must be 'none'")
    for rel in THEME_FILES:
        path = repo_root / rel
        if not path.exists():
            errors.append(f"[Gate 5 Theme] Missing theme file: {rel}")
            continue
        content = path.read_text(encoding="utf-8")
        upper = content.upper()
        for tid in REQUIRED_THEME_IDS:
            if f'"{tid}"' not in content and f"'{tid}'" not in content:
                errors.append(f"[Gate 5 Theme] Theme ID '{tid}' missing in {rel}")
        for bad in FORBIDDEN_LEGACY_HEXES:
            bare_bad = bad.lstrip("#")
            if bad in upper or f"0XFF{bare_bad}" in upper:
                errors.append(f"[Gate 5 Theme] Legacy blue-tinted hex {bad} found in {rel}")
        for mode in ("light", "dark"):
            for key in TOKEN_KEYS_TO_MATCH:
                hex_val = colors[mode][key].upper()
                bare = hex_val.lstrip("#")
                if hex_val not in upper and f"0XFF{bare}" not in upper and f"0X{bare}" not in upper:
                    errors.append(f"[Gate 5 Theme] Token {mode}.{key} ({hex_val}) missing in {rel}")
    return errors


def check_lines_shell_and_docker(repo_root: Path) -> List[str]:
    errors: List[str] = []
    for path in iter_owned_files(repo_root):
        try:
            lines = path.read_text(encoding="utf-8").splitlines()
        except UnicodeDecodeError:
            continue
        if len(lines) > MAX_LINES:
            errors.append(f"[Gate 6 LineCap] {path.relative_to(repo_root)} has {len(lines)} lines (max {MAX_LINES})")
        if path.suffix == ".sh":
            proc = subprocess.run(["bash", "-n", str(path)], capture_output=True, text=True, check=False)
            if proc.returncode != 0:
                errors.append(f"[Gate 6 Shell] bash -n failed for {path.relative_to(repo_root)}: {proc.stderr.strip()}")

    for rel_df in ("packaging/routeros-oci/Dockerfile", "packaging/relay/Dockerfile"):
        dockerfile = repo_root / rel_df
        if not dockerfile.exists():
            errors.append(f"[Gate 6 Docker] Missing {rel_df}")
            continue
        from_lines = [
            ln.strip()
            for ln in dockerfile.read_text(encoding="utf-8").splitlines()
            if ln.strip().upper().startswith("FROM ")
        ]
        if not from_lines or from_lines[-1].lower() != "from scratch":
            errors.append(f"[Gate 6 Docker] {rel_df} final stage must be 'FROM scratch' (got {from_lines[-1:]!r})")
    return errors


def run_all_checks(repo_root: Path) -> List[str]:
    checks = (check_zero_emoji, check_android_permissions, check_linux_systemd, check_ffi_and_licenses, check_theme_tokens, check_lines_shell_and_docker, check_lowercase_brand)
    return [err for fn in checks for err in fn(repo_root)]


def copy_repo_subset(src_root: Path, dst_root: Path) -> None:
    ign = shutil.ignore_patterns(".build", "__pycache__", ".git")
    for rel in (*OWNED_ROOTS, "design/tokens"):
        src = src_root / rel
        if src.exists():
            shutil.copytree(src, dst_root / rel, dirs_exist_ok=True, ignore=ign)
    copy_brand_subset(src_root, dst_root)


def run_selftest(repo_root: Path) -> int:
    mutations = [
        ("illegal_android_permission", _mutate_android_permission),
        ("missing_systemd_no_new_privs", _mutate_systemd),
        ("injected_cartoon_emoji", _mutate_emoji),
        ("missing_ffi_symbol", _mutate_ffi_symbol),
        ("non_scratch_dockerfile", _mutate_dockerfile),
        ("broken_c_include_path", _mutate_c_include),
        ("swift_silgen_name_ffi", _mutate_swift_silgen),
        ("csharp_handle_toint32_truncation", _mutate_csharp_toint32),
        ("legacy_blue_theme_hex", _mutate_legacy_theme),
        *BRAND_SELFTEST_MUTATIONS,
    ]
    for name, mutator in mutations:
        with tempfile.TemporaryDirectory(prefix=f"flx-selftest-{name}-") as tmp:
            sandbox = Path(tmp)
            copy_repo_subset(repo_root, sandbox)
            mutator(sandbox)
            errs = run_all_checks(sandbox)
            if not errs:
                print(f"FAIL selftest: mutation '{name}' was NOT caught!", file=sys.stderr)
                return 1
            print(f"PASS selftest mutation '{name}': caught ({errs[0]})")
    print(f"PASS verify-platform-shells.py --selftest ({len(mutations)}/{len(mutations)} negative mutations caught)")
    return 0


def _mutate_android_permission(root: Path) -> None:
    p = root / "clients/android/app/src/main/AndroidManifest.xml"
    p.write_text(p.read_text(encoding="utf-8").replace("</manifest>", '    <uses-permission android:name="android.permission.ACCESS_FINE_LOCATION" />\n</manifest>'), encoding="utf-8")

def _mutate_systemd(root: Path) -> None:
    p = root / "clients/linux/systemd/flx-daemon.service"
    p.write_text(p.read_text(encoding="utf-8").replace("NoNewPrivileges=true", "NoNewPrivileges=false"), encoding="utf-8")

def _mutate_emoji(root: Path) -> None:
    p = root / "clients/ios/Sources/FlxIosCore/FlxThemeTokens.swift"
    p.write_text(p.read_text(encoding="utf-8") + "\n// injected: \U0001F680\n", encoding="utf-8")

def _mutate_ffi_symbol(root: Path) -> None:
    p = root / "clients/windows/FlxService/FlxCoreNative.cs"
    p.write_text(p.read_text(encoding="utf-8").replace("flx_tunnel_start_with_fd", "flx_removed_symbol"), encoding="utf-8")

def _mutate_dockerfile(root: Path) -> None:
    p = root / "packaging/routeros-oci/Dockerfile"
    p.write_text(p.read_text(encoding="utf-8").replace("FROM scratch", "FROM ubuntu:24.04"), encoding="utf-8")

def _mutate_c_include(root: Path) -> None:
    p = root / "clients/android/app/src/main/cpp/flx_jni.c"
    p.write_text(p.read_text(encoding="utf-8").replace('"../../../../../../packaging/ffi/flx_core.h"', '"../../../../../../../packaging/ffi/flx_core.h"'), encoding="utf-8")

def _mutate_swift_silgen(root: Path) -> None:
    p = root / "clients/ios/Sources/FlxIosCore/FlxCoreFfiBridge.swift"
    p.write_text(p.read_text(encoding="utf-8") + '\n@_silgen_name("flx_abi_version") func bad() -> UInt32\n', encoding="utf-8")

def _mutate_csharp_toint32(root: Path) -> None:
    p = root / "clients/windows/FlxService/FlxWindowsService.cs"
    p.write_text(p.read_text(encoding="utf-8").replace("_wintunSession, configJson", "_wintunSession.ToInt32(), configJson"), encoding="utf-8")

def _mutate_legacy_theme(root: Path) -> None:
    p = root / "clients/android/app/src/main/java/dev/flx/android/ui/FlxPalette.java"
    p.write_text(p.read_text(encoding="utf-8") + "\n// drifted legacy accent #2F6FEB\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description="flx Wave 3 platform shell & packaging gate")
    parser.add_argument("--check", action="store_true", help="Run all positive verification gates")
    parser.add_argument("--selftest", action="store_true", help="Run negative-control mutation tests")
    args = parser.parse_args()
    repo_root = Path(__file__).resolve().parents[2]
    if not args.check and not args.selftest:
        args.check = True
    if args.check:
        errors = run_all_checks(repo_root)
        if errors:
            for err in errors:
                print(f"FAIL: {err}", file=sys.stderr)
            return 1
        file_count = sum(1 for _ in iter_owned_files(repo_root))
        symbols = extract_ffi_symbols(repo_root / "packaging/ffi/flx_core.h")
        print(
            f"PASS verify-platform-shells.py --check ({file_count} files verified, {len(symbols)} FFI symbols aligned across all bridges, "
            f"C-ABI/include/Swift-CFlxCore/Win64-IntPtr/V1-pure-neutral-dual-theme/Android/systemd/Docker/Emoji/LineCap clean)"
        )
    return run_selftest(repo_root) if args.selftest else 0


if __name__ == "__main__":
    raise SystemExit(main())
