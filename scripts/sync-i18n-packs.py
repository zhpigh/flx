#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Deterministic SSOT -> design/i18n/packs/*.json & manifest.json generator and verifier.

Zero third-party dependencies (Python 3 standard library only).

Usage:
  python3 scripts/sync-i18n-packs.py --sync --ssot /path/to/flx-design.html
  python3 scripts/sync-i18n-packs.py --check
  python3 scripts/sync-i18n-packs.py --check --ssot /path/to/flx-design.html
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Set, Tuple

sys.dont_write_bytecode = True

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from sync_i18n_translations import (  # noqa: E402
    ANDROID_KEY_TO_SSOT_ZH,
    CANONICAL_MATRIX,
    HARMONY_KEY_TO_SSOT_ZH,
    MATRIX_LANGS,
    UI_DEPRECATED_OVERRIDES,
    UI_NON_LATIN_NATIVE,
)

REPO_ROOT = SCRIPT_DIR.parent
PACKS_DIR = REPO_ROOT / "design/i18n/packs"
MANIFEST_PATH = PACKS_DIR / "manifest.json"
UI_COPY_SOURCE = REPO_ROOT / "clients/macos/scripts/ui-copy-6locales.json"
DEFAULT_SSOT_PATH = Path(
    "/Users/zhanping/Library/Application Support/orca/chat-scratch/"
    "2198e2e5c176fa2cd00a84d94aa77ea9/flx-design.html"
)

MANIFEST_VERSION = "1.1.0"
ALL_30_OPTIONS: List[str] = [
    "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt",
    "it", "nl", "ru", "uk", "pl", "tr", "ar", "fa", "he", "hi",
    "th", "vi", "id", "ms", "sv", "da", "nb", "fi", "cs", "el",
]
BUILTIN_LOCALES: List[str] = ["zh-CN", "en"]
DYNAMIC_27: List[str] = [c for c in ALL_30_OPTIONS if c not in ("system", "zh-CN", "en")]
RTL_CODES: Set[str] = {"ar", "fa", "he"}
NON_LATIN_PACKS: Set[str] = {"zh-TW", "ja", "ko", "ru", "uk", "ar", "fa", "he", "hi", "th", "el"}

DEPRECATED_TERMS_SC: Tuple[str, ...] = (
    "尚未配对其他设备",
    "配对新设备",
    "短配对码",
    "去配对",
    "扫码配对",
)
DEPRECATED_TERMS_TC: Tuple[str, ...] = (
    "尚未配對其他裝置",
    "配對新裝置",
    "短配對碼",
    "去配對",
    "掃碼配對",
)
CANONICAL_REQUIRED_V1_KEYS: Tuple[str, ...] = (
    "尚未连接其他设备",
    "添加设备",
    "分享链接",
    "配对短码",
    "连接设备",
    "完成任意一项配置后，首页将自动切换为实时网络总览",
    "当前不经过 flx 代理，全部流量直接连接",
    "附近的设备",
    "连接帮助",
    "去开启本机共享",
    "扫一扫",
)

HAN_RE = re.compile(r"[\u4E00-\u9FFF\u3400-\u4DBF]")
SIMP_ONLY_CHARS = set(
    "体设网络节点规则认启闭连线换备输录删复贴扫滤称态权仅无暂隐护简传总览导处订阅测验迟馈级关页码号数"
)
JS_PAIR_RE = re.compile(r"'((?:\\'|[^'])*)'\s*:\s*'((?:\\'|[^'])*)'")


def _unescape_js_sq(s: str) -> str:
    return (
        s.replace("\\'", "'")
        .replace('\\"', '"')
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\\", "\\")
    )


def _extract_balanced_block(src: str, start_idx: int, open_ch: str = "{", close_ch: str = "}") -> str:
    i = src.find(open_ch, start_idx)
    if i < 0:
        raise ValueError(f"Could not find '{open_ch}' starting at {start_idx}")
    depth = 0
    in_str: Optional[str] = None
    escaped = False
    for j in range(i, len(src)):
        ch = src[j]
        if in_str:
            if escaped:
                escaped = False
            elif ch == "\\":
                escaped = True
            elif ch == in_str:
                in_str = None
        else:
            if ch in ("'", '"', "`"):
                in_str = ch
            elif ch == open_ch:
                depth += 1
            elif ch == close_ch:
                depth -= 1
                if depth == 0:
                    return src[i : j + 1]
    raise ValueError(f"Unbalanced '{open_ch}' starting at {start_idx}")


def _parse_js_kv_object(block: str) -> Dict[str, str]:
    out: Dict[str, str] = {}
    for m in JS_PAIR_RE.finditer(block):
        out[_unescape_js_sq(m.group(1))] = _unescape_js_sq(m.group(2))
    return out


def parse_ssot_html(ssot_path: Path) -> Dict[str, Any]:
    src = ssot_path.read_text(encoding="utf-8")

    en_idx = src.index("const FLX_I18N_EN = {")
    en_map = _parse_js_kv_object(_extract_balanced_block(src, en_idx))

    tw_idx = src.index("const FLX_I18N_ZHTW_TERMS = {")
    tw_terms = _parse_js_kv_object(_extract_balanced_block(src, tw_idx))

    m_pairs = re.search(r"const FLX_SC2TC_PAIRS = '([^']+)';", src)
    if not m_pairs:
        raise ValueError("Missing FLX_SC2TC_PAIRS in SSOT")
    pairs_str = m_pairs.group(1)
    sc2tc: Dict[str, str] = {}
    for idx in range(0, len(pairs_str) - 1, 2):
        s_ch, t_ch = pairs_str[idx], pairs_str[idx + 1]
        if s_ch != t_ch:
            sc2tc[s_ch] = t_ch

    loc_idx = src.index("const FLX_I18N_LOCALES = {")
    loc_block = _extract_balanced_block(src, loc_idx)
    locales: Dict[str, Dict[str, str]] = {}
    for m in re.finditer(r"(?:^|\n)\s*([a-z]{2}(?:-[A-Z]{2})?)\s*:\s*\{", loc_block):
        lc = m.group(1)
        sub = _extract_balanced_block(loc_block, m.start())
        locales[lc] = _parse_js_kv_object(sub)

    m_langs = re.search(r"const FLX_I18N_MATRIX_LANGS = (\[[^\]]+\]);", src)
    if not m_langs:
        raise ValueError("Missing FLX_I18N_MATRIX_LANGS in SSOT")
    matrix_langs: List[str] = json.loads(m_langs.group(1))

    mat_idx = src.index("const FLX_I18N_MATRIX = {")
    matrix: Dict[str, List[str]] = json.loads(_extract_balanced_block(src, mat_idx))

    prose_idx = src.index("const FLX_I18N_EN_PROSE = {")
    en_prose: Dict[str, str] = json.loads(_extract_balanced_block(src, prose_idx))
    en_map.update(en_prose)

    # Parse hydrateCanonicalLocales() Stage-1 Object.assign block & extraLoc
    hyd_idx = src.index("function hydrateCanonicalLocales()")
    hyd_end = src.index("// === FLX_I18N_MATRIX_END ===", hyd_idx)
    hyd_src = src[hyd_idx:hyd_end]

    oa_idx = hyd_src.index("Object.assign(FLX_I18N_EN, FLX_I18N_EN_PROSE,")
    stage1_block = _extract_balanced_block(hyd_src, oa_idx)
    en_map.update(_parse_js_kv_object(stage1_block))

    # Apply FLX_I18N_MATRIX exactly as flx-design.html does
    for col_idx, lc in enumerate(matrix_langs):
        if lc == "en":
            for k, arr in matrix.items():
                en_map[k] = arr[col_idx]
        else:
            locales.setdefault(lc, {})
            for k, arr in matrix.items():
                locales[lc][k] = arr[col_idx]

    en_map["添加设备"] = "Add Device"
    en_map["+ 添加设备"] = "+ Add Device"

    ex_idx = hyd_src.index("const extraLoc = {")
    ex_block = _extract_balanced_block(hyd_src, ex_idx)
    for m in re.finditer(r"(?:^|\n)\s*([a-z]{2}(?:-[A-Z]{2})?)\s*:\s*\{", ex_block):
        lc = m.group(1)
        locales.setdefault(lc, {}).update(_parse_js_kv_object(_extract_balanced_block(ex_block, m.start())))

    return {
        "en_map": en_map,
        "tw_terms": tw_terms,
        "sc2tc": sc2tc,
        "locales": locales,
        "matrix_langs": matrix_langs,
        "matrix": matrix,
    }


def is_deprecated_text(text: str) -> bool:
    return any(t in text for t in DEPRECATED_TERMS_SC) or any(t in text for t in DEPRECATED_TERMS_TC)


def to_traditional_zh(text: str, tw_terms: Dict[str, str], sc2tc: Dict[str, str]) -> str:
    out = text
    for k in sorted(tw_terms.keys(), key=len, reverse=True):
        if k in out:
            out = out.replace(k, tw_terms[k])
    res = "".join(sc2tc.get(ch, ch) for ch in out)
    # Strip any residual simplified chars with explicit Traditional equivalents
    extra_tc = {"闭": "閉", "阅": "閱", "码": "碼", "页": "頁", "仅": "僅", "暂": "暫", "隐": "隱"}
    return "".join(extra_tc.get(ch, ch) for ch in res)


def resolve_ssot_translation(
    zh_key: str,
    code: str,
    ssot: Dict[str, Any],
    existing_v1: Dict[str, str],
) -> str:
    # 1. Explicit curated canonical matrix takes highest priority for Stage-1 canonical & leak-sensitive keys
    if zh_key in CANONICAL_MATRIX:
        if code == "zh-TW":
            return to_traditional_zh(zh_key, ssot["tw_terms"], ssot["sc2tc"])
        if code in MATRIX_LANGS:
            return CANONICAL_MATRIX[zh_key][MATRIX_LANGS.index(code)]

    # 2. Preserve existing verified native translation (prevents regressions in existing client tests!)
    if zh_key in existing_v1 and existing_v1[zh_key] and not is_deprecated_text(existing_v1[zh_key]):
        val = existing_v1[zh_key]
        if code == "zh-TW":
            return to_traditional_zh(val, ssot["tw_terms"], ssot["sc2tc"])
        if code == "ja" or not HAN_RE.search(val):
            return val

    # 3. Traditional Chinese deterministic conversion from SSOT terms + sc2tc table
    if code == "zh-TW":
        return to_traditional_zh(zh_key, ssot["tw_terms"], ssot["sc2tc"])

    # 4. SSOT locale dictionary (includes 800-key FLX_I18N_MATRIX + FLX_I18N_LOCALES + extraLoc)
    loc_hit = ssot["locales"].get(code, {}).get(zh_key)
    if loc_hit and not is_deprecated_text(loc_hit):
        if code == "ja" or not HAN_RE.search(loc_hit):
            return loc_hit

    # 5. Fallback to SSOT English (safe for all non-EN_UI_LEAK_RE strings)
    en_val = ssot["en_map"].get(zh_key, "")
    if en_val and not HAN_RE.search(en_val):
        return en_val
    raise ValueError(f"Unable to resolve leak-free translation for ({code}, {zh_key!r})")


def sync_packs(ssot_path: Path) -> Dict[str, Any]:
    ssot = parse_ssot_html(ssot_path)
    ui_entries: Dict[str, Dict[str, str]] = json.loads(UI_COPY_SOURCE.read_text(encoding="utf-8"))["entries"]
    all_ui_keys = sorted(ui_entries.keys())

    # Load all existing packs first
    existing_packs: Dict[str, Dict[str, Any]] = {}
    for code in DYNAMIC_27:
        p = PACKS_DIR / f"{code}.json"
        existing_packs[code] = json.loads(p.read_text(encoding="utf-8"))

    # Build authoritative unified v1 keyset:
    # (all non-deprecated SSOT ZH keys) UNION (all existing non-deprecated v1 keys across packs) UNION (canonical required)
    existing_v1_union: Set[str] = set()
    for doc in existing_packs.values():
        existing_v1_union.update(doc.get("v1", {}).keys())
    unified_v1_keys = sorted(
        k
        for k in (set(ssot["en_map"].keys()) | existing_v1_union | set(CANONICAL_MATRIX.keys()) | set(CANONICAL_REQUIRED_V1_KEYS))
        if not is_deprecated_text(k)
    )

    # Authoritative unified android & harmony keysets
    existing_android_union: Set[str] = set()
    existing_harmony_union: Set[str] = set()
    for doc in existing_packs.values():
        existing_android_union.update(doc.get("android", {}).keys())
        existing_harmony_union.update(doc.get("harmony", {}).keys())
    unified_android_keys = sorted(existing_android_union | set(ANDROID_KEY_TO_SSOT_ZH.keys()))
    unified_harmony_keys = sorted(existing_harmony_union | set(HARMONY_KEY_TO_SSOT_ZH.keys()))

    # Reference translations from existing ja/de/ar/zh-TW ui tables
    ref_ui_by_lang = {code: dict(existing_packs[code].get("ui", {})) for code in DYNAMIC_27}

    manifest_packs: Dict[str, Any] = {}
    for code in DYNAMIC_27:
        old_doc = existing_packs[code]
        old_v1 = old_doc.get("v1", {})
        old_ui = ref_ui_by_lang[code]
        old_android = old_doc.get("android", {})
        old_harmony = old_doc.get("harmony", {})

        # 1. Build symmetric v1
        new_v1: Dict[str, str] = {}
        for k in unified_v1_keys:
            new_v1[k] = resolve_ssot_translation(k, code, ssot, old_v1)

        # 2. Build 100% symmetric ui (1,090 keys in ALL 27 packs)
        new_ui: Dict[str, str] = {}
        for k in all_ui_keys:
            if k in UI_DEPRECATED_OVERRIDES:
                new_ui[k] = new_v1[UI_DEPRECATED_OVERRIDES[k]]
                continue
            if k in old_ui and old_ui[k] and not is_deprecated_text(old_ui[k]):
                val = old_ui[k]
                new_ui[k] = to_traditional_zh(val, ssot["tw_terms"], ssot["sc2tc"]) if code == "zh-TW" else val
                continue
            if code in UI_NON_LATIN_NATIVE.get(k, {}):
                new_ui[k] = UI_NON_LATIN_NATIVE[k][code]
                continue
            # Check if ui entry's zh-Hans maps directly to a translated v1 key
            zh_src = ui_entries[k].get("zh-Hans", "")
            if zh_src and zh_src in new_v1 and not is_deprecated_text(zh_src):
                cand = new_v1[zh_src]
                # Preserve exact placeholders from English ui key if any
                en_phs = sorted(re.findall(r"\{[^}]+\}", ui_entries[k].get("en", "")))
                cand_phs = sorted(re.findall(r"\{[^}]+\}", cand))
                if en_phs == cand_phs:
                    new_ui[k] = cand
                    continue
            if code == "zh-TW":
                new_ui[k] = to_traditional_zh(zh_src or ui_entries[k]["en"], ssot["tw_terms"], ssot["sc2tc"])
            else:
                new_ui[k] = ui_entries[k]["en"]

        # 3. Build 100% symmetric android
        new_android: Dict[str, str] = {}
        for k in unified_android_keys:
            if k in ANDROID_KEY_TO_SSOT_ZH:
                zh_ref = ANDROID_KEY_TO_SSOT_ZH[k]
                new_android[k] = new_v1[zh_ref] if zh_ref in new_v1 else resolve_ssot_translation(zh_ref, code, ssot, old_v1)
            elif k in old_android and (old_android[k] != "" or k == "home.nodes_prefix") and not is_deprecated_text(old_android[k]):
                val = old_android[k]
                new_android[k] = to_traditional_zh(val, ssot["tw_terms"], ssot["sc2tc"]) if code == "zh-TW" else val
            else:
                raise ValueError(f"Missing android key translation for ({code}, {k})")

        # 4. Build 100% symmetric harmony
        new_harmony: Dict[str, str] = {}
        for k in unified_harmony_keys:
            if k in HARMONY_KEY_TO_SSOT_ZH:
                zh_ref = HARMONY_KEY_TO_SSOT_ZH[k]
                new_harmony[k] = new_v1[zh_ref] if zh_ref in new_v1 else resolve_ssot_translation(zh_ref, code, ssot, old_v1)
            elif k in old_harmony and old_harmony[k] and not is_deprecated_text(old_harmony[k]):
                val = old_harmony[k]
                new_harmony[k] = to_traditional_zh(val, ssot["tw_terms"], ssot["sc2tc"]) if code == "zh-TW" else val
            else:
                raise ValueError(f"Missing harmony key translation for ({code}, {k})")

        out_doc = {
            "schema_version": 1,
            "code": code,
            "dir": "rtl" if code in RTL_CODES else "ltr",
            "system_label": old_doc["system_label"],
            "theme": old_doc["theme"],
            "v1": new_v1,
            "ui": new_ui,
            "android": new_android,
            "harmony": new_harmony,
        }
        raw = (json.dumps(out_doc, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        out_path = PACKS_DIR / f"{code}.json"
        out_path.write_bytes(raw)

        manifest_packs[code] = {
            "file": f"{code}.json",
            "dir": out_doc["dir"],
            "system_label": out_doc["system_label"],
            "bytes": len(raw),
            "sha256": hashlib.sha256(raw).hexdigest(),
            "counts": {
                "v1": len(new_v1),
                "ui": len(new_ui),
                "android": len(new_android),
                "harmony": len(new_harmony),
            },
        }

    manifest_doc = {
        "schema_version": 1,
        "version": MANIFEST_VERSION,
        "builtin_locales": BUILTIN_LOCALES,
        "default_preference": "system",
        "fallback_locale": "en",
        "all_options": ALL_30_OPTIONS,
        "packs": manifest_packs,
    }
    MANIFEST_PATH.write_text(json.dumps(manifest_doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return {
        "version": MANIFEST_VERSION,
        "packs": len(manifest_packs),
        "v1": len(unified_v1_keys),
        "ui": len(all_ui_keys),
        "android": len(unified_android_keys),
        "harmony": len(unified_harmony_keys),
    }


def check_packs(ssot_path: Optional[Path] = None) -> List[str]:
    errors: List[str] = []
    if not MANIFEST_PATH.is_file():
        return ["Missing design/i18n/packs/manifest.json"]
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    if manifest.get("version") != MANIFEST_VERSION:
        errors.append(f"manifest.json version={manifest.get('version')!r}, expected {MANIFEST_VERSION!r}")

    packs_meta = manifest.get("packs") or {}
    if sorted(packs_meta.keys()) != sorted(DYNAMIC_27):
        return ["manifest.json packs does not match 27 dynamic languages"]

    ref_keys: Dict[str, Set[str]] = {}
    for code in DYNAMIC_27:
        p = PACKS_DIR / f"{code}.json"
        if not p.is_file():
            errors.append(f"Missing pack {p}")
            continue
        raw = p.read_bytes()
        sha = hashlib.sha256(raw).hexdigest()
        meta = packs_meta[code]
        if meta.get("sha256") != sha or meta.get("bytes") != len(raw):
            errors.append(f"{code}.json sha256/bytes mismatch against manifest.json")
        doc = json.loads(raw.decode("utf-8"))
        counts = meta.get("counts") or {}
        for sec in ("v1", "ui", "android", "harmony"):
            tbl = doc.get(sec) or {}
            if counts.get(sec) != len(tbl):
                errors.append(f"{code}.json manifest counts.{sec}={counts.get(sec)} != {len(tbl)}")
            kset = set(tbl.keys())
            if sec not in ref_keys:
                ref_keys[sec] = kset
            elif kset != ref_keys[sec]:
                errors.append(f"{code}.json {sec} keyset asymmetric ({len(kset)} != {len(ref_keys[sec])})")
            for k, v in tbl.items():
                if is_deprecated_text(k) or is_deprecated_text(str(v)):
                    errors.append(f"Deprecated term in {code}.{sec}[{k}] = {v!r}")
                if code not in ("zh-TW", "ja") and HAN_RE.search(str(v)):
                    errors.append(f"CJK leak in {code}.{sec}[{k}] = {v!r}")
                if code == "zh-TW" and any(ch in SIMP_ONLY_CHARS for ch in str(v)):
                    errors.append(f"Simplified char leak in zh-TW.{sec}[{k}] = {v!r}")
        for req_k in CANONICAL_REQUIRED_V1_KEYS:
            if req_k not in (doc.get("v1") or {}):
                errors.append(f"Missing canonical key {req_k!r} in {code}.v1")

    if ssot_path is not None and ssot_path.is_file():
        ssot = parse_ssot_html(ssot_path)
        expected_ssot = {k for k in ssot["en_map"] if not is_deprecated_text(k)}
        missing_ssot = sorted(expected_ssot - ref_keys.get("v1", set()))
        if missing_ssot:
            errors.append(f"Missing {len(missing_ssot)} SSOT keys in packs[v1]: {missing_ssot[:10]}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description="Sync and validate flx 27 dynamic i18n packs from SSOT")
    parser.add_argument("--sync", action="store_true", help="Regenerate all 27 packs and manifest.json from SSOT")
    parser.add_argument("--check", action="store_true", help="Verify packs symmetry, hashes, and canonical terms")
    parser.add_argument("--ssot", type=Path, default=None, help="Path to finalized flx-design.html SSOT")
    args = parser.parse_args()

    if not args.sync and not args.check:
        args.check = True

    if args.sync:
        ssot = args.ssot or DEFAULT_SSOT_PATH
        if not ssot.is_file():
            print(f"FAIL: SSOT file not found at {ssot}", file=sys.stderr)
            return 1
        summary = sync_packs(ssot)
        print(
            f"SYNCED design/i18n/packs/ (manifest v{summary['version']}, {summary['packs']} packs: "
            f"v1={summary['v1']}, ui={summary['ui']}, android={summary['android']}, harmony={summary['harmony']})"
        )

    if args.check:
        errs = check_packs(args.ssot)
        if errs:
            for e in errs[:40]:
                print(f"FAIL: {e}", file=sys.stderr)
            print(f"Total sync-i18n-packs errors: {len(errs)}", file=sys.stderr)
            return 1
        print("PASS sync-i18n-packs.py --check (27 packs 100% symmetric across v1/ui/android/harmony, 0 deprecated, 0 leaks)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
