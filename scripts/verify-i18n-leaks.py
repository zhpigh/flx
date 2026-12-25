#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Permanent i18n mixed-language leak & dynamic-pack architecture gate for flx.

Zero external dependencies (Python 3 standard library only).
Usage:
  python3 scripts/verify-i18n-leaks.py --check
  python3 scripts/verify-i18n-leaks.py --selftest
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import sys
import tempfile
from pathlib import Path
from typing import Dict, List, Set

sys.dont_write_bytecode = True

ALL_30_OPTIONS = [
    "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt",
    "it", "nl", "ru", "uk", "pl", "tr", "ar", "fa", "he", "hi",
    "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el",
]
BUILTIN_LOCALES = ["zh-CN", "en"]
DYNAMIC_27 = [c for c in ALL_30_OPTIONS if c not in ("system", "zh-CN", "en")]
RTL_CODES = {"ar", "fa", "he"}
HAN_RE = re.compile(r"[\u4E00-\u9FFF\u3400-\u4DBF]")

# Simplified-only characters that MUST NOT leak into Traditional Chinese (zh-TW)
SIMP_ONLY_CHARS = set(
    "体设网络节点规则认启闭连线换备输录删复贴扫滤称态权仅无暂隐护简传总览导处订阅测验迟馈级关页码号数"
)

# High-signal English UI words that MUST NOT leak untranslated into non-Latin scripts
NON_LATIN_PACKS = {"zh-TW", "ja", "ko", "ru", "uk", "ar", "fa", "he", "hi", "th", "el"}
DEPRECATED_TERMS = (
    "尚未配对其他设备", "配对新设备", "短配对码", "去配对", "扫码配对",
    "尚未配對其他裝置", "配對新裝置", "短配對碼", "去配對", "掃碼配對",
)
CANONICAL_REQUIRED_V1_KEYS = (
    "尚未连接其他设备",
    "添加设备",
    "分享链接",
    "配对短码",
    "连接设备",
    "完成任意一项配置后，首页将自动切换为实时网络总览",
    "当前不经过 flx 代理，全部流量直接连接",
    "去开启本机共享",
    "共享所在物理内网",
)
EN_UI_LEAK_RE = re.compile(
    r"\b(Settings|Cancel|Delete|Connected|Disconnected|Timeout|Unknown|Loading|Save|"
    r"Copied|Enable|Disable|Refresh|Search|Error|Success|Pending|Online|Offline|"
    r"Fallback|Overview|Topology|Permissions|Subscriptions|Unavailable)\b"
)
TECH_STRIP_RE = re.compile(
    r"\{[^}]+\}|flx://\S+|https?://\S+|feedback@flx\.dev|google\.com|StrictHold|"
    r"GitHub Issue|Shadowrocket|OpenAI|localhost|Finder|macOS|iOS|iPadOS|Android|"
    r"Windows|Linux|HarmonyOS|GeoSite|GeoIP|Fake-IP|AnyTLS|VLESS|VMess|Trojan|"
    r"Hysteria2|TUIC|WireGuard|Shadowsocks|Clash|flxbackup"
)


def _semver_tuple(ver: str) -> tuple[int, ...]:
    try:
        return tuple(int(p) for p in str(ver).split("."))
    except ValueError:
        return (0,)


def _find_deprecated(text: str) -> str | None:
    for term in DEPRECATED_TERMS:
        if term in text:
            return term
    return None


def check_dynamic_packs(repo_root: Path) -> List[str]:
    errors: List[str] = []
    packs_dir = repo_root / "design/i18n/packs"
    manifest_path = packs_dir / "manifest.json"
    if not manifest_path.is_file():
        return ["[Gate 1 Packs] Missing design/i18n/packs/manifest.json"]
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except Exception as exc:
        return [f"[Gate 1 Packs] Invalid manifest.json: {exc}"]

    if manifest.get("all_options") != ALL_30_OPTIONS:
        errors.append("[Gate 1 Packs] manifest.json all_options must match exact 30 FLX_LANG_OPTS")
    if manifest.get("builtin_locales") != BUILTIN_LOCALES:
        errors.append("[Gate 1 Packs] manifest.json builtin_locales must be ['zh-CN', 'en']")
    if manifest.get("default_preference") != "system" or manifest.get("fallback_locale") != "en":
        errors.append("[Gate 1 Packs] manifest.json must require default_preference='system' and fallback_locale='en'")
    if _semver_tuple(manifest.get("version", "0.0.0")) < (1, 1, 0):
        errors.append(f"[Gate 1 Packs] manifest.json version {manifest.get('version')!r} must be >= 1.1.0")

    packs_meta = manifest.get("packs") or {}
    if sorted(packs_meta.keys()) != sorted(DYNAMIC_27):
        errors.append(f"[Gate 1 Packs] manifest.json packs keys mismatch (expected 27 dynamic languages)")
        return errors

    ref_v1_keys: Set[str] = set()
    ref_ui_keys: Set[str] = set()
    ref_android_keys: Set[str] = set()
    ref_harmony_keys: Set[str] = set()

    for code in DYNAMIC_27:
        p = packs_dir / f"{code}.json"
        if not p.is_file():
            errors.append(f"[Gate 1 Packs] Missing pack file design/i18n/packs/{code}.json")
            continue
        raw = p.read_bytes()
        sha = hashlib.sha256(raw).hexdigest()
        meta = packs_meta.get(code, {})
        if meta.get("sha256") != sha:
            errors.append(f"[Gate 1 Packs] SHA-256 mismatch for {code}.json")
        if meta.get("bytes") != len(raw):
            errors.append(f"[Gate 1 Packs] Byte size mismatch for {code}.json")
        try:
            doc = json.loads(raw.decode("utf-8"))
        except Exception as exc:
            errors.append(f"[Gate 1 Packs] Corrupt JSON in {code}.json: {exc}")
            continue
        expected_dir = "rtl" if code in RTL_CODES else "ltr"
        if doc.get("code") != code or doc.get("dir") != expected_dir:
            errors.append(f"[Gate 1 Packs] Invalid code/dir header in {code}.json")
        if not doc.get("system_label"):
            errors.append(f"[Gate 1 Packs] Missing system_label in {code}.json")

        v1 = doc.get("v1") or {}
        ui = doc.get("ui") or {}
        android = doc.get("android") or {}
        harmony = doc.get("harmony") or {}
        expected_counts = {"v1": len(v1), "ui": len(ui), "android": len(android), "harmony": len(harmony)}
        if meta.get("counts") != expected_counts:
            errors.append(f"[Gate 1 Packs] manifest.json counts mismatch for {code}.json: {meta.get('counts')} != {expected_counts}")

        if not ref_v1_keys:
            ref_v1_keys = set(v1.keys())
            ref_ui_keys = set(ui.keys())
            ref_android_keys = set(android.keys())
            ref_harmony_keys = set(harmony.keys())
            if not ref_ui_keys:
                errors.append(f"[Gate 2 Parity] {code}.json ui section must not be empty")
        else:
            if set(v1.keys()) != ref_v1_keys:
                errors.append(f"[Gate 2 Parity] {code}.json v1 key count {len(v1)} != {len(ref_v1_keys)}")
            if set(ui.keys()) != ref_ui_keys:
                errors.append(f"[Gate 2 Parity] {code}.json ui key count {len(ui)} != {len(ref_ui_keys)}")
            if set(android.keys()) != ref_android_keys:
                errors.append(f"[Gate 2 Parity] {code}.json android key count {len(android)} != {len(ref_android_keys)}")
            if set(harmony.keys()) != ref_harmony_keys:
                errors.append(f"[Gate 2 Parity] {code}.json harmony key count {len(harmony)} != {len(ref_harmony_keys)}")

        for req_k in CANONICAL_REQUIRED_V1_KEYS:
            if req_k not in v1 or not v1[req_k]:
                errors.append(f"[Gate 2 Canonical] Missing required Stage-1 key {req_k!r} in {code}.v1")

        for sec_name, table in (("v1", v1), ("ui", ui), ("android", android), ("harmony", harmony)):
            for k, v in table.items():
                dep_k = _find_deprecated(k)
                if dep_k:
                    errors.append(f"[Gate 3 Deprecated] Deprecated term {dep_k!r} in key {code}.{sec_name}[{k}]")
                if not isinstance(v, str) or (v == "" and k != "home.nodes_prefix"):
                    errors.append(f"[Gate 3 Leak] Empty {code}.{sec_name}[{k}]")
                    continue
                dep_v = _find_deprecated(v)
                if dep_v:
                    errors.append(f"[Gate 3 Deprecated] Deprecated term {dep_v!r} in value {code}.{sec_name}[{k}] = {v!r}")
                if code not in ("zh-TW", "ja") and HAN_RE.search(v):
                    errors.append(f"[Gate 3 Leak] Chinese char leaked in {code}.{sec_name}[{k}] = {v!r}")
                if code == "zh-TW":
                    bad_simp = [c for c in v if c in SIMP_ONLY_CHARS]
                    if bad_simp:
                        errors.append(f"[Gate 3 Leak] Simplified char(s) {''.join(sorted(set(bad_simp)))} in zh-TW.{sec_name}[{k}] = {v!r}")
                if code in NON_LATIN_PACKS:
                    cleaned = TECH_STRIP_RE.sub("", v)
                    m = EN_UI_LEAK_RE.search(cleaned)
                    if m:
                        errors.append(f"[Gate 3 Leak] English UI word {m.group(0)!r} in {code}.{sec_name}[{k}] = {v!r}")
                if sec_name == "v1":
                    if sorted(re.findall(r"\{[0-9]+\}", k)) != sorted(re.findall(r"\{[0-9]+\}", v)):
                        errors.append(f"[Gate 3 Placeholder] Mismatch in {code}.v1[{k}] -> {v!r}")
    return errors


def check_client_builtin_only_and_30_options(repo_root: Path) -> List[str]:
    errors: List[str] = []
    # 1. macOS pack-ui-copy.py must pack ONLY en + zh-Hans into FlxCopyBlob.c
    pack_py = repo_root / "clients/macos/scripts/pack-ui-copy.py"
    if pack_py.is_file():
        txt = pack_py.read_text(encoding="utf-8")
        if 'LOCALES = ["en", "zh-Hans"]' not in txt or 'v1_locs = ["en"]' not in txt:
            errors.append("[Gate 4 BuiltinOnly] clients/macos/scripts/pack-ui-copy.py must compile ONLY en + zh-Hans")
    # 2. macOS GlobalLocaleModels.swift must expose all 30 codes
    mac_models = repo_root / "clients/macos/Sources/FlxClientCore/GlobalLocaleModels.swift"
    if mac_models.is_file():
        txt = mac_models.read_text(encoding="utf-8")
        for code in ALL_30_OPTIONS:
            if f'"{code}"' not in txt:
                errors.append(f"[Gate 4 Options] Missing {code!r} in macOS GlobalLocaleModels.swift")
    # 3. Android must expose all 30 options, compile only EN+ZH, and not ship extra values-de/es/ja/ko strings.xml
    and_strings = repo_root / "clients/android/app/src/main/java/dev/flx/android/ui/FlxStrings.java"
    if and_strings.is_file():
        txt = and_strings.read_text(encoding="utf-8")
        for code in ALL_30_OPTIONS:
            if f'{{"{code}"' not in txt:
                errors.append(f"[Gate 4 Options] Missing {code!r} in Android FlxStrings.java")
        if "ZHT" in txt or "initZhtJaKo" in txt:
            errors.append("[Gate 4 BuiltinOnly] Android FlxStrings.java must not embed static ZHT/JA/KO tables")
    for extra_res in ("values-de", "values-es", "values-ja", "values-ko"):
        if (repo_root / "clients/android/app/src/main/res" / extra_res / "strings.xml").exists():
            errors.append(f"[Gate 4 BuiltinOnly] Android res/{extra_res}/strings.xml must not be statically bundled")
    # 4. HarmonyOS, iOS, Windows, Linux must not hardcode static ja/ar/ko tables
    h_i18n = repo_root / "clients/harmonyos/entry/src/main/ets/i18n/FlxHarmonyI18n.ets"
    if h_i18n.is_file():
        txt = h_i18n.read_text(encoding="utf-8")
        if "'ja': {" in txt or "'ar': {" in txt:
            errors.append("[Gate 4 BuiltinOnly] HarmonyOS FlxHarmonyI18n.ets must not embed static ja/ar tables")
    lin_w30 = repo_root / "clients/linux/gtk4/flx_wave3031_models.py"
    if lin_w30.is_file():
        txt = lin_w30.read_text(encoding="utf-8")
        if '"ja": {' in txt or '"de": {' in txt:
            errors.append("[Gate 4 BuiltinOnly] Linux flx_wave3031_models.py must not embed static ja/de tables")
    return errors


def run_all_checks(repo_root: Path) -> List[str]:
    return check_dynamic_packs(repo_root) + check_client_builtin_only_and_30_options(repo_root)


def run_selftest(repo_root: Path) -> int:
    def _mut_cjk_in_fr(root: Path) -> None:
        p = root / "design/i18n/packs/fr.json"
        doc = json.loads(p.read_text(encoding="utf-8"))
        doc["v1"]["首页"] = "Accueil 首页"
        raw = (json.dumps(doc, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        p.write_bytes(raw)
        mp = root / "design/i18n/packs/manifest.json"
        m = json.loads(mp.read_text(encoding="utf-8"))
        m["packs"]["fr"]["sha256"] = hashlib.sha256(raw).hexdigest()
        m["packs"]["fr"]["bytes"] = len(raw)
        mp.write_text(json.dumps(m, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    def _mut_en_in_ko(root: Path) -> None:
        p = root / "design/i18n/packs/ko.json"
        doc = json.loads(p.read_text(encoding="utf-8"))
        doc["v1"]["设置"] = "Settings"
        raw = (json.dumps(doc, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        p.write_bytes(raw)
        mp = root / "design/i18n/packs/manifest.json"
        m = json.loads(mp.read_text(encoding="utf-8"))
        m["packs"]["ko"]["sha256"] = hashlib.sha256(raw).hexdigest()
        m["packs"]["ko"]["bytes"] = len(raw)
        mp.write_text(json.dumps(m, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    def _mut_simp_in_tw(root: Path) -> None:
        p = root / "design/i18n/packs/zh-TW.json"
        doc = json.loads(p.read_text(encoding="utf-8"))
        doc["v1"]["设置"] = "设置"
        raw = (json.dumps(doc, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        p.write_bytes(raw)
        mp = root / "design/i18n/packs/manifest.json"
        m = json.loads(mp.read_text(encoding="utf-8"))
        m["packs"]["zh-TW"]["sha256"] = hashlib.sha256(raw).hexdigest()
        m["packs"]["zh-TW"]["bytes"] = len(raw)
        mp.write_text(json.dumps(m, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    def _mut_sha_tamper(root: Path) -> None:
        p = root / "design/i18n/packs/de.json"
        p.write_text(p.read_text(encoding="utf-8") + " ", encoding="utf-8")

    def _mut_builtin_bloat(root: Path) -> None:
        p = root / "clients/macos/scripts/pack-ui-copy.py"
        p.write_text(p.read_text(encoding="utf-8").replace('LOCALES = ["en", "zh-Hans"]', 'LOCALES = ["en", "zh-Hans", "ja"]'), encoding="utf-8")

    def _mut_ui_asymmetry(root: Path) -> None:
        p = root / "design/i18n/packs/fr.json"
        doc = json.loads(p.read_text(encoding="utf-8"))
        first_ui_key = next(iter(doc["ui"]))
        del doc["ui"][first_ui_key]
        raw = (json.dumps(doc, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        p.write_bytes(raw)
        mp = root / "design/i18n/packs/manifest.json"
        m = json.loads(mp.read_text(encoding="utf-8"))
        m["packs"]["fr"]["sha256"] = hashlib.sha256(raw).hexdigest()
        m["packs"]["fr"]["bytes"] = len(raw)
        m["packs"]["fr"]["counts"]["ui"] = len(doc["ui"])
        mp.write_text(json.dumps(m, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    def _mut_deprecated_term(root: Path) -> None:
        mp = root / "design/i18n/packs/manifest.json"
        m = json.loads(mp.read_text(encoding="utf-8"))
        for code in DYNAMIC_27:
            p = root / f"design/i18n/packs/{code}.json"
            doc = json.loads(p.read_text(encoding="utf-8"))
            doc["v1"]["配对新设备"] = "Pair New Device"
            raw = (json.dumps(doc, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
            p.write_bytes(raw)
            m["packs"][code]["sha256"] = hashlib.sha256(raw).hexdigest()
            m["packs"][code]["bytes"] = len(raw)
            m["packs"][code]["counts"]["v1"] = len(doc["v1"])
        mp.write_text(json.dumps(m, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    def _mut_missing_canonical(root: Path) -> None:
        mp = root / "design/i18n/packs/manifest.json"
        m = json.loads(mp.read_text(encoding="utf-8"))
        for code in DYNAMIC_27:
            p = root / f"design/i18n/packs/{code}.json"
            doc = json.loads(p.read_text(encoding="utf-8"))
            doc["v1"].pop("添加设备", None)
            raw = (json.dumps(doc, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
            p.write_bytes(raw)
            m["packs"][code]["sha256"] = hashlib.sha256(raw).hexdigest()
            m["packs"][code]["bytes"] = len(raw)
            m["packs"][code]["counts"]["v1"] = len(doc["v1"])
        mp.write_text(json.dumps(m, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    mutations = [
        ("cjk_leak_in_fr", _mut_cjk_in_fr),
        ("english_leak_in_ko", _mut_en_in_ko),
        ("simplified_leak_in_zh_tw", _mut_simp_in_tw),
        ("pack_sha256_tamper", _mut_sha_tamper),
        ("compiled_builtin_bloat", _mut_builtin_bloat),
        ("ui_key_asymmetry", _mut_ui_asymmetry),
        ("deprecated_term_reintroduced", _mut_deprecated_term),
        ("missing_canonical_key", _mut_missing_canonical),
    ]
    subset_dirs = [
        "design/i18n/packs",
        "clients/macos/scripts",
        "clients/macos/Sources/FlxClientCore",
        "clients/android/app/src/main/java/dev/flx/android/ui",
        "clients/android/app/src/main/res",
        "clients/harmonyos/entry/src/main/ets/i18n",
        "clients/linux/gtk4",
    ]
    for name, fn in mutations:
        with tempfile.TemporaryDirectory(prefix=f"flx-i18n-selftest-{name}-") as tmp:
            sb = Path(tmp)
            for rel in subset_dirs:
                src = repo_root / rel
                if src.exists():
                    shutil.copytree(src, sb / rel, dirs_exist_ok=True)
            fn(sb)
            errs = run_all_checks(sb)
            if not errs:
                print(f"FAIL selftest: mutation '{name}' was NOT caught!", file=sys.stderr)
                return 1
            print(f"PASS selftest '{name}': caught ({errs[0]})")
    print(f"PASS verify-i18n-leaks.py --selftest ({len(mutations)}/{len(mutations)} negative mutations caught)")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="flx i18n mixed-language leak & dynamic pack gate")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--selftest", action="store_true")
    args = parser.parse_args()
    repo_root = Path(__file__).resolve().parents[1]
    if not args.check and not args.selftest:
        args.check = True
    if args.check:
        errs = run_all_checks(repo_root)
        if errs:
            for e in errs[:40]:
                print(f"FAIL: {e}", file=sys.stderr)
            print(f"Total i18n gate errors: {len(errs)}", file=sys.stderr)
            return 1
        print(f"PASS verify-i18n-leaks.py --check (30 options, 2 built-in zh-CN+en, 27 dynamic packs SHA-256 & 0-leak verified)")
    return run_selftest(repo_root) if args.selftest else 0


if __name__ == "__main__":
    raise SystemExit(main())
