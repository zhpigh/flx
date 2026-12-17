#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Lowercase brand naming ('flx') regression guard across all flx clients & packaging.

Enforces the Wave 41 invariant: user-facing product name, bundle dir ('flx.app'),
CFBundleName/CFBundleDisplayName, browser extension manifest name/short_name,
Router WebUI <title>, Linux .desktop Name=, Windows DisplayName/AppName, and
Android/TV/Wear/HarmonyOS app_name MUST stay strictly lowercase 'flx'.
"""

from __future__ import annotations

import json
import plistlib
import re
import shutil
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Callable, List, Sequence, Tuple

BRAND_EXTRA_FILES: Tuple[str, ...] = (
    "clients/macos/scripts/build-and-verify-macos.sh",
    "clients/browser-extension/manifest.chrome.json",
    "clients/browser-extension/manifest.firefox.json",
    "clients/browser-extension/popup/popup.html",
    "clients/browser-extension/safari/Info.plist",
    "clients/browser-extension/safari/Info.plist.template",
    "clients/browser-extension/native-messaging/install-native-host-macos.sh",
    "clients/router-webui/public/index.html",
    "clients/watch/wear-os/res/values/strings.xml",
    "scripts/perf-ratchet.sh",
    "docs/integration/flx-link-core-jvs-v0.1.md",
)

PLIST_KEY_VAL_RE = re.compile(
    r"<key>(CFBundle(?:Display)?Name)</key>\s*<string>([^<]*)</string>",
    re.MULTILINE,
)
TITLE_RE = re.compile(r"<title>([^<]*)</title>", re.IGNORECASE)


def copy_brand_subset(src_root: Path, dst_root: Path) -> None:
    for rel in BRAND_EXTRA_FILES:
        src = src_root / rel
        if src.is_file():
            dst = dst_root / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)


def _check_plist_xml(path: Path, rel: str, errors: List[str]) -> None:
    if not path.is_file():
        errors.append(f"[Gate 7 Brand] Missing {rel}")
        return
    data = plistlib.loads(path.read_bytes())
    for key in ("CFBundleName", "CFBundleDisplayName"):
        val = data.get(key)
        if val != "flx":
            errors.append(f"[Gate 7 Brand] {rel} {key}={val!r} must be 'flx'")


def _check_android_strings(path: Path, rel: str, errors: List[str]) -> None:
    if not path.is_file():
        errors.append(f"[Gate 7 Brand] Missing {rel}")
        return
    root = ET.parse(path).getroot()
    app_names = [e.text for e in root.findall("string") if e.attrib.get("name") == "app_name"]
    if app_names != ["flx"]:
        errors.append(f"[Gate 7 Brand] {rel} app_name={app_names!r} must be ['flx']")


def check_lowercase_brand(repo_root: Path) -> List[str]:
    errors: List[str] = []

    # 1. macOS bundle dir 'flx.app' & Info.plist keys + scripts/docs zero 'Flx.app'
    mac_script = repo_root / "clients/macos/scripts/build-and-verify-macos.sh"
    if not mac_script.is_file():
        errors.append("[Gate 7 Brand] Missing clients/macos/scripts/build-and-verify-macos.sh")
    else:
        txt = mac_script.read_text(encoding="utf-8")
        if 'APP_BUNDLE="$DIST_DIR/flx.app"' not in txt:
            errors.append("[Gate 7 Brand] build-and-verify-macos.sh must set APP_BUNDLE=\"$DIST_DIR/flx.app\"")
        if "Flx.app" in txt:
            errors.append("[Gate 7 Brand] build-and-verify-macos.sh contains forbidden uppercase 'Flx.app'")
        plist_matches = PLIST_KEY_VAL_RE.findall(txt)
        seen_plist_keys = set()
        for key, val in plist_matches:
            seen_plist_keys.add(key)
            if val != "flx":
                errors.append(f"[Gate 7 Brand] macOS Info.plist {key}={val!r} must be 'flx'")
        for key in ("CFBundleName", "CFBundleDisplayName"):
            if key not in seen_plist_keys:
                errors.append(f"[Gate 7 Brand] macOS Info.plist missing required key {key}")

    for rel in (
        "scripts/perf-ratchet.sh",
        "clients/browser-extension/native-messaging/install-native-host-macos.sh",
        "docs/integration/flx-link-core-jvs-v0.1.md",
    ):
        p = repo_root / rel
        if not p.is_file():
            errors.append(f"[Gate 7 Brand] Missing {rel}")
        elif "Flx.app" in p.read_text(encoding="utf-8"):
            errors.append(f"[Gate 7 Brand] {rel} contains forbidden uppercase 'Flx.app'")

    # 2. Browser extension manifests, popup title & Safari Info.plist
    for rel in (
        "clients/browser-extension/manifest.chrome.json",
        "clients/browser-extension/manifest.firefox.json",
    ):
        p = repo_root / rel
        if not p.is_file():
            errors.append(f"[Gate 7 Brand] Missing {rel}")
            continue
        mf = json.loads(p.read_text(encoding="utf-8"))
        for field in ("name", "short_name"):
            if mf.get(field) != "flx":
                errors.append(f"[Gate 7 Brand] {rel} {field}={mf.get(field)!r} must be 'flx'")
        if mf.get("action", {}).get("default_title") != "flx":
            errors.append(f"[Gate 7 Brand] {rel} action.default_title must be 'flx'")

    for rel in (
        "clients/browser-extension/safari/Info.plist",
        "clients/browser-extension/safari/Info.plist.template",
    ):
        _check_plist_xml(repo_root / rel, rel, errors)

    # 3. HTML <title> strictly 'flx' (Router WebUI + Extension popup)
    for rel in (
        "clients/router-webui/public/index.html",
        "clients/browser-extension/popup/popup.html",
    ):
        p = repo_root / rel
        if not p.is_file():
            errors.append(f"[Gate 7 Brand] Missing {rel}")
            continue
        m = TITLE_RE.search(p.read_text(encoding="utf-8"))
        if not m or m.group(1) != "flx":
            errors.append(f"[Gate 7 Brand] {rel} <title>={m.group(1) if m else None!r} must be 'flx'")

    # 4. Linux .desktop Name=flx & GTK4 window title
    linux_pkg = repo_root / "clients/linux/scripts/build-linux-packages.sh"
    if linux_pkg.is_file():
        ltxt = linux_pkg.read_text(encoding="utf-8")
        if "\nName=flx\n" not in ltxt or "Name=Flx" in ltxt:
            errors.append("[Gate 7 Brand] build-linux-packages.sh .desktop entry must declare Name=flx")
        if "\nPackage: flx\n" not in ltxt:
            errors.append("[Gate 7 Brand] build-linux-packages.sh .deb control must declare Package: flx")
    else:
        errors.append("[Gate 7 Brand] Missing clients/linux/scripts/build-linux-packages.sh")

    # 5. Windows MSIX DisplayName & Inno AppName
    appx = repo_root / "clients/windows/Installer/AppxManifest.xml"
    if appx.is_file():
        root = ET.parse(appx).getroot()
        ns = {
            "f": "http://schemas.microsoft.com/appx/manifest/foundation/windows10",
            "uap": "http://schemas.microsoft.com/appx/manifest/uap/windows10",
        }
        disp = root.find("f:Properties/f:DisplayName", ns)
        vis = root.find("f:Applications/f:Application/uap:VisualElements", ns)
        if disp is None or disp.text != "flx":
            errors.append("[Gate 7 Brand] AppxManifest.xml Properties/DisplayName must be 'flx'")
        if vis is None or vis.attrib.get("DisplayName") != "flx":
            errors.append("[Gate 7 Brand] AppxManifest.xml VisualElements DisplayName must be 'flx'")
    else:
        errors.append("[Gate 7 Brand] Missing clients/windows/Installer/AppxManifest.xml")

    iss = repo_root / "clients/windows/Installer/flx-setup.iss"
    if not iss.is_file():
        errors.append("[Gate 7 Brand] Missing clients/windows/Installer/flx-setup.iss")
    else:
        itxt = iss.read_text(encoding="utf-8")
        if "\nAppName=flx\n" not in itxt or "\nDefaultGroupName=flx\n" not in itxt:
            errors.append("[Gate 7 Brand] flx-setup.iss must set AppName=flx and DefaultGroupName=flx")

    # 6. Android (all locales), Android TV, Wear OS, HarmonyOS & OpenWrt
    res_dir = repo_root / "clients/android/app/src/main/res"
    if not res_dir.is_dir():
        errors.append("[Gate 7 Brand] Missing clients/android/app/src/main/res")
    else:
        android_strings = sorted(res_dir.glob("values*/strings.xml"))
        if not android_strings:
            errors.append("[Gate 7 Brand] Missing Android values*/strings.xml under clients/android/app/src/main/res")
        for sp in android_strings:
            _check_android_strings(sp, str(sp.relative_to(repo_root)), errors)
    for rel in (
        "clients/tv/android-tv/res/values/strings.xml",
        "clients/watch/wear-os/res/values/strings.xml",
    ):
        _check_android_strings(repo_root / rel, rel, errors)

    hm = repo_root / "clients/harmonyos/AppScope/resources/base/element/string.json"
    if not hm.is_file():
        errors.append("[Gate 7 Brand] Missing clients/harmonyos/AppScope/resources/base/element/string.json")
    else:
        hm_map = {e["name"]: e["value"] for e in json.loads(hm.read_text(encoding="utf-8")).get("string", [])}
        if hm_map.get("app_name") != "flx":
            errors.append(f"[Gate 7 Brand] HarmonyOS app_name={hm_map.get('app_name')!r} must be 'flx'")

    owrt = repo_root / "packaging/openwrt/Makefile"
    if not owrt.is_file():
        errors.append("[Gate 7 Brand] Missing packaging/openwrt/Makefile")
    elif "\nPKG_NAME:=flx\n" not in owrt.read_text(encoding="utf-8"):
        errors.append("[Gate 7 Brand] packaging/openwrt/Makefile must declare PKG_NAME:=flx")

    return errors


def _mutate_macos_bundle_case(root: Path) -> None:
    p = root / "clients/macos/scripts/build-and-verify-macos.sh"
    p.write_text(p.read_text(encoding="utf-8").replace('APP_BUNDLE="$DIST_DIR/flx.app"', 'APP_BUNDLE="$DIST_DIR/Flx.app"'), encoding="utf-8")


def _mutate_ext_manifest_case(root: Path) -> None:
    p = root / "clients/browser-extension/manifest.chrome.json"
    p.write_text(p.read_text(encoding="utf-8").replace('"name": "flx"', '"name": "Flx"', 1), encoding="utf-8")


def _mutate_router_title_case(root: Path) -> None:
    p = root / "clients/router-webui/public/index.html"
    p.write_text(p.read_text(encoding="utf-8").replace("<title>flx</title>", "<title>Flx</title>", 1), encoding="utf-8")


def _mutate_linux_desktop_case(root: Path) -> None:
    p = root / "clients/linux/scripts/build-linux-packages.sh"
    p.write_text(p.read_text(encoding="utf-8").replace("\nName=flx\n", "\nName=Flx\n", 1), encoding="utf-8")


def _mutate_duplicate_plist_shadow(root: Path) -> None:
    p = root / "clients/macos/scripts/build-and-verify-macos.sh"
    dup = "<key>CFBundleName</key><string>Flx</string>\n"
    p.write_text(dup + p.read_text(encoding="utf-8"), encoding="utf-8")


def _mutate_missing_inno_setup(root: Path) -> None:
    (root / "clients/windows/Installer/flx-setup.iss").unlink()


BRAND_SELFTEST_MUTATIONS: Sequence[Tuple[str, Callable[[Path], None]]] = (
    ("uppercase_macos_app_bundle", _mutate_macos_bundle_case),
    ("uppercase_extension_manifest_name", _mutate_ext_manifest_case),
    ("uppercase_router_webui_title", _mutate_router_title_case),
    ("uppercase_linux_desktop_name", _mutate_linux_desktop_case),
    ("duplicate_plist_key_shadow", _mutate_duplicate_plist_shadow),
    ("missing_windows_inno_setup", _mutate_missing_inno_setup),
)
