#!/usr/bin/env python3
"""Millisecond global locale pack & manifest synchronization gate for flx.

Zero third-party dependencies (Python 3 standard library only).

Subcommands / modes:
  --check (default)      Validate locales/manifest.json and all locale JSON packs.
  --selftest             Run 7 negative mutation tests in isolated temp directories
                         and assert non-zero exit codes for every violation.
  --scaffold <bcp47>     Emit a standard JSON skeleton for any on-demand locale.
"""

from __future__ import annotations

import argparse
import gzip
import json
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
from typing import Any, Dict, List, Optional, Sequence, Set, Tuple

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_LOCALES_DIR = REPO_ROOT / "locales"
DEFAULT_REGISTRY_RS = REPO_ROOT / "crates" / "flx-i18n" / "src" / "registry_data.rs"

MAX_PACK_GZIP_BYTES = 5 * 1024       # 5 KB per locale pack
MAX_MANIFEST_GZIP_BYTES = 10 * 1024  # 10 KB for 200+ locale manifest

# Technical and brand tokens permitted to stay verbatim in non-English translations
TECHNICAL_TERM_ALLOWLIST: Set[str] = {
    "flx",
    "flxctl",
    "daemon",
    "audit",
    "mcp",
    "dns",
    "tun",
    "fake-ip",
    "http",
    "https",
    "socks5",
    "cli",
    "url",
    "ai",
    "uuid",
    "tcp",
    "udp",
    "ip",
    "ipv4",
    "ipv6",
    "cidr",
    "tls",
    "ms",
    "system",
    "light",
    "dark",
}

# Locales permitted to contain CJK ideographs / fullwidth CJK punctuation
CJK_ALLOWED_LOCALES: Set[str] = {
    "zh-Hans",
    "zh-Hant",
    "zh-TW",
    "zh-HK",
    "zh-MO",
    "zh-SG",
    "ja",
}

# Expected RTL primary/full locale codes in manifest
REQUIRED_RTL_LOCALES: Set[str] = {
    "ae",
    "ar",
    "ar-EG",
    "ar-SA",
    "dv",
    "fa",
    "he",
    "ks",
    "ps",
    "sd",
    "ug",
    "ur",
    "yi",
}

# Traditional Chinese regional tags that MUST explicitly fall back to zh-Hant -> en (NEVER zh-Hans)
TRADITIONAL_CHINESE_REGIONAL: Tuple[str, ...] = ("zh-TW", "zh-HK", "zh-MO")

# Non-Latin script locale -> (script label, compiled regex)
NON_LATIN_SCRIPT_REGEXES: Dict[str, Tuple[str, re.Pattern[str]]] = {
    "zh-Hans": ("CJK Ideographs", re.compile(r"[\u3400-\u4DBF\u4E00-\u9FFF]")),
    "zh-Hant": ("CJK Ideographs", re.compile(r"[\u3400-\u4DBF\u4E00-\u9FFF]")),
    "ja": ("Japanese Kana", re.compile(r"[\u3040-\u309F\u30A0-\u30FF]")),
    "ko": ("Korean Hangul", re.compile(r"[\u1100-\u11FF\u3130-\u318F\uAC00-\uD7AF]")),
    "ru": ("Cyrillic", re.compile(r"[\u0400-\u04FF]")),
    "uk": ("Cyrillic", re.compile(r"[\u0400-\u04FF]")),
    "ar": ("Arabic", re.compile(r"[\u0600-\u06FF\u0750-\u077F\uFB50-\uFDFF\uFE70-\uFEFF]")),
    "fa": ("Persian/Arabic", re.compile(r"[\u0600-\u06FF\u0750-\u077F\uFB50-\uFDFF\uFE70-\uFEFF]")),
    "ur": ("Urdu/Arabic", re.compile(r"[\u0600-\u06FF\u0750-\u077F\uFB50-\uFDFF\uFE70-\uFEFF]")),
    "he": ("Hebrew", re.compile(r"[\u0590-\u05FF]")),
    "hi": ("Devanagari", re.compile(r"[\u0900-\u097F]")),
    "bn": ("Bengali", re.compile(r"[\u0980-\u09FF]")),
    "th": ("Thai", re.compile(r"[\u0E00-\u0E7F]")),
}

CJK_LEAK_RE = re.compile(
    r"[\u3000-\u303F\u3040-\u30FF\u3400-\u4DBF\u4E00-\u9FFF\uFF00-\uFFEF\U00020000-\U0002A6DF]"
)

EMOJI_FORBIDDEN_RE = re.compile(
    r"[\u2600-\u26FF\u2700-\u27BF\uFE0F"
    r"\U0001F000-\U0001F0FF\U0001F1E6-\U0001F1FF"
    r"\U0001F300-\U0001F5FF\U0001F600-\U0001F64F"
    r"\U0001F680-\U0001F6FF\U0001F700-\U0001F7FF"
    r"\U0001F800-\U0001F8FF\U0001F900-\U0001F9FF"
    r"\U0001FA00-\U0001FAFF]"
)

PLACEHOLDER_RE = re.compile(r"\{([^{}]+)\}")
VALID_PLACEHOLDER_NAME_RE = re.compile(r"^[A-Za-z0-9_]+$")
PRINTF_RE = re.compile(r"(?<!%)%(?:[0-9]+\$)?[-+#0 ]*(?:[0-9]+)?(?:\.[0-9]+)?[sdiufxXeEgGocp]")
WORD_TOKEN_RE = re.compile(r"[A-Za-z][A-Za-z0-9_-]*")
TODO_MARKER_RE = re.compile(r"^TODO\([^)]+\):")
RUST_ENTRY_RE = re.compile(
    r'entry\(\s*"([^"]+)"\s*,\s*"([^"]+)"\s*,\s*"([^"]+)"\s*,\s*([LR])\s*,?\s*\)',
    re.MULTILINE,
)


def extract_placeholders(template: str) -> Tuple[Set[str], List[str]]:
    """Return (all placeholder names found inside {...}, invalid placeholder names)."""
    found: Set[str] = set()
    invalid: List[str] = []
    for match in PLACEHOLDER_RE.finditer(template):
        name = match.group(1)
        found.add(name)
        if not VALID_PLACEHOLDER_NAME_RE.match(name):
            invalid.append(name)
    return found, invalid


def contains_printf_placeholder(template: str) -> bool:
    return bool(PRINTF_RE.search(template))


def contains_cjk(text: str) -> bool:
    return bool(CJK_LEAK_RE.search(text))


def contains_emoji(text: str) -> bool:
    return bool(EMOJI_FORBIDDEN_RE.search(text))


def contains_target_script(text: str, pattern: re.Pattern[str]) -> bool:
    return bool(pattern.search(text))


def non_technical_english_word_count(en_text: str) -> int:
    """Count English words outside {placeholders} and TECHNICAL_TERM_ALLOWLIST."""
    stripped = PLACEHOLDER_RE.sub(" ", en_text)
    words = [w for w in WORD_TOKEN_RE.findall(stripped) if w.lower() not in TECHNICAL_TERM_ALLOWLIST]
    return len(words)


def gzip_size_bytes(raw_bytes: bytes) -> int:
    return len(gzip.compress(raw_bytes, compresslevel=9))


def load_json_file(path: pathlib.Path, violations: List[str]) -> Optional[Any]:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception as exc:
        violations.append(f"{path.name}: failed to parse JSON ({exc})")
        return None


def validate_manifest(
    locales_dir: pathlib.Path,
    pack_files_on_disk: Dict[str, pathlib.Path],
    violations: List[str],
    registry_rs_path: Optional[pathlib.Path] = None,
) -> Tuple[int, int, Dict[str, Dict[str, Any]]]:
    """Validate locales/manifest.json and return (locale_count, manifest_gz_bytes, entry_by_code)."""
    manifest_path = locales_dir / "manifest.json"
    if not manifest_path.is_file():
        violations.append(f"manifest.json: missing file at {manifest_path}")
        return 0, 0, {}

    raw_bytes = manifest_path.read_bytes()
    manifest_gz = gzip_size_bytes(raw_bytes)
    if manifest_gz >= MAX_MANIFEST_GZIP_BYTES:
        violations.append(
            f"manifest.json: gzip size {manifest_gz} B exceeds budget (< {MAX_MANIFEST_GZIP_BYTES} B)"
        )

    data = load_json_file(manifest_path, violations)
    if not isinstance(data, dict):
        violations.append("manifest.json: top-level JSON must be an object")
        return 0, manifest_gz, {}

    locales = data.get("locales")
    if not isinstance(locales, list) or len(locales) < 200:
        count = len(locales) if isinstance(locales, list) else 0
        violations.append(f"manifest.json: expected >= 200 locale entries, found {count}")
        return count, manifest_gz, {}

    entry_by_code: Dict[str, Dict[str, Any]] = {}
    valid_tiers = {"builtin", "external_pack", "on_demand"}
    valid_dirs = {"ltr", "rtl"}

    for idx, item in enumerate(locales):
        if not isinstance(item, dict):
            violations.append(f"manifest.json: locales[{idx}] must be an object")
            continue
        code = item.get("code")
        endonym = item.get("endonym")
        english_name = item.get("english_name")
        direction = item.get("dir")
        fallback = item.get("fallback")
        tier = item.get("tier")
        pack_file = item.get("pack_file")

        if not isinstance(code, str) or not code.strip():
            violations.append(f"manifest.json: locales[{idx}] missing valid 'code'")
            continue
        if code in entry_by_code:
            violations.append(f"manifest.json: duplicate locale code '{code}'")
            continue
        entry_by_code[code] = item

        if not isinstance(endonym, str) or not endonym.strip():
            violations.append(f"manifest.json: '{code}' missing non-empty 'endonym'")
        if not isinstance(english_name, str) or not english_name.strip():
            violations.append(f"manifest.json: '{code}' missing non-empty 'english_name'")
        if direction not in valid_dirs:
            violations.append(f"manifest.json: '{code}' invalid dir {direction!r}")
        if not isinstance(fallback, list) or not all(isinstance(x, str) and x for x in fallback):
            violations.append(f"manifest.json: '{code}' invalid fallback chain {fallback!r}")
        else:
            if code != "en" and (not fallback or fallback[-1] != "en"):
                violations.append(f"manifest.json: '{code}' fallback must end with 'en', got {fallback!r}")
        if tier not in valid_tiers:
            violations.append(f"manifest.json: '{code}' invalid tier {tier!r}")

        if tier in ("builtin", "external_pack"):
            expected_rel = f"locales/{code}.json"
            if pack_file != expected_rel:
                violations.append(
                    f"manifest.json: '{code}' ({tier}) pack_file must be {expected_rel!r}, got {pack_file!r}"
                )
            if code not in pack_files_on_disk:
                violations.append(
                    f"manifest.json: '{code}' ({tier}) references missing pack file {expected_rel}"
                )
        elif tier == "on_demand" and pack_file is not None:
            violations.append(
                f"manifest.json: '{code}' (on_demand) must have pack_file=null, got {pack_file!r}"
            )

    # Explicit Traditional Chinese fallback chain checks (NEVER zh-Hans!)
    for trad in TRADITIONAL_CHINESE_REGIONAL:
        entry = entry_by_code.get(trad)
        if not entry:
            violations.append(f"manifest.json: missing required Traditional Chinese entry '{trad}'")
            continue
        fb = entry.get("fallback", [])
        if "zh-Hant" not in fb:
            violations.append(f"manifest.json: '{trad}' must explicitly fall back to 'zh-Hant', got {fb!r}")
        if "zh-Hans" in fb:
            violations.append(f"manifest.json: '{trad}' must NEVER fall back to 'zh-Hans', got {fb!r}")

    zh_sg = entry_by_code.get("zh-SG")
    if zh_sg:
        fb = zh_sg.get("fallback", [])
        if "zh-Hans" not in fb or fb[-1] != "en":
            violations.append(f"manifest.json: 'zh-SG' must fall back to ['zh-Hans', 'en'], got {fb!r}")

    # RTL direction invariants
    for rtl_code in sorted(REQUIRED_RTL_LOCALES):
        entry = entry_by_code.get(rtl_code)
        if not entry:
            violations.append(f"manifest.json: missing required RTL locale '{rtl_code}'")
        elif entry.get("dir") != "rtl":
            violations.append(
                f"manifest.json: RTL locale '{rtl_code}' must have dir=='rtl', got {entry.get('dir')!r}"
            )

    # Tier counts & disk parity
    builtin_codes = {c for c, e in entry_by_code.items() if e.get("tier") == "builtin"}
    external_codes = {c for c, e in entry_by_code.items() if e.get("tier") == "external_pack"}
    if builtin_codes != {"en", "zh-Hans"}:
        violations.append(f"manifest.json: builtin tier must be {{'en', 'zh-Hans'}}, got {sorted(builtin_codes)}")
    if len(external_codes) < 24:
        violations.append(f"manifest.json: expected >= 24 external_pack entries, found {len(external_codes)}")

    registered_packs = builtin_codes | external_codes
    unregistered = sorted(set(pack_files_on_disk.keys()) - registered_packs)
    if unregistered:
        violations.append(f"manifest.json: pack files on disk not registered as builtin/external_pack: {unregistered}")

    # Optional cross-check against crates/flx-i18n/src/registry_data.rs
    if registry_rs_path and registry_rs_path.is_file():
        rs_text = registry_rs_path.read_text(encoding="utf-8")
        rs_entries = {
            code: (endonym, english_name, "rtl" if d == "R" else "ltr")
            for code, endonym, english_name, d in RUST_ENTRY_RE.findall(rs_text)
        }
        if rs_entries:
            rs_codes = set(rs_entries.keys())
            mf_codes = set(entry_by_code.keys())
            missing_from_mf = sorted(rs_codes - mf_codes)
            extra_in_mf = sorted(mf_codes - rs_codes)
            if missing_from_mf:
                violations.append(f"manifest.json: missing codes from Rust registry: {missing_from_mf[:10]}")
            if extra_in_mf:
                violations.append(f"manifest.json: extra codes not in Rust registry: {extra_in_mf[:10]}")
            for code, (r_endo, r_en, r_dir) in rs_entries.items():
                if code in entry_by_code:
                    e = entry_by_code[code]
                    if (e.get("endonym"), e.get("english_name"), e.get("dir")) != (r_endo, r_en, r_dir):
                        violations.append(
                            f"manifest.json: metadata mismatch with registry_data.rs for '{code}'"
                        )

    return len(entry_by_code), manifest_gz, entry_by_code


def check_locales(
    locales_dir: pathlib.Path,
    registry_rs_path: Optional[pathlib.Path] = None,
    quiet: bool = False,
) -> Tuple[int, List[str], Dict[str, Any]]:
    started = time.perf_counter()
    violations: List[str] = []

    if not locales_dir.is_dir():
        return 1, [f"locales directory does not exist: {locales_dir}"], {}

    pack_files: Dict[str, pathlib.Path] = {}
    for p in sorted(locales_dir.glob("*.json")):
        if p.name == "manifest.json":
            continue
        pack_files[p.stem] = p

    en_path = pack_files.get("en")
    if not en_path:
        return 1, [f"Missing authoritative source pack: {locales_dir / 'en.json'}"], {}

    en_data = load_json_file(en_path, violations)
    if not isinstance(en_data, dict):
        return 1, violations or ["en.json must be a JSON object"], {}

    en_keys: Set[str] = set(en_data.keys())
    en_placeholders: Dict[str, Set[str]] = {}
    for k, v in en_data.items():
        if not isinstance(v, str) or not v.strip():
            violations.append(f"en.json[{k}]: value must be a non-empty string")
            en_placeholders[k] = set()
            continue
        phs, invalid = extract_placeholders(v)
        if invalid:
            violations.append(f"en.json[{k}]: invalid placeholder name(s) {invalid}")
        en_placeholders[k] = phs

    # Validate manifest.json
    locale_count, manifest_gz, _entry_by_code = validate_manifest(
        locales_dir,
        pack_files,
        violations,
        registry_rs_path=registry_rs_path,
    )

    max_pack_gz = 0
    max_pack_name = ""

    # Validate every locale pack
    for code, path in sorted(pack_files.items()):
        raw_bytes = path.read_bytes()
        gz_bytes = gzip_size_bytes(raw_bytes)
        if gz_bytes > max_pack_gz:
            max_pack_gz = gz_bytes
            max_pack_name = path.name
        if gz_bytes >= MAX_PACK_GZIP_BYTES:
            violations.append(
                f"{path.name}: gzip size {gz_bytes} B exceeds single-pack budget (< {MAX_PACK_GZIP_BYTES} B)"
            )

        pack = en_data if code == "en" else load_json_file(path, violations)
        if not isinstance(pack, dict):
            violations.append(f"{path.name}: top-level JSON must be an object")
            continue

        # 1. Symmetric difference of keys must be strictly empty
        pack_keys = set(pack.keys())
        missing_keys = sorted(en_keys - pack_keys)
        extra_keys = sorted(pack_keys - en_keys)
        if missing_keys:
            violations.append(f"{path.name}: missing {len(missing_keys)} key(s): {missing_keys[:5]}")
        if extra_keys:
            violations.append(f"{path.name}: extra {len(extra_keys)} key(s): {extra_keys[:5]}")

        script_rule = NON_LATIN_SCRIPT_REGEXES.get(code)
        is_cjk_allowed = code in CJK_ALLOWED_LOCALES
        is_english = code == "en" or code.startswith("en-")

        for key in sorted(en_keys & pack_keys):
            val = pack[key]
            en_val = en_data[key]

            # 2a. Non-empty string & no scaffold TODO remnants
            if not isinstance(val, str) or not val.strip():
                violations.append(f"{path.name}[{key}]: empty or non-string translation")
                continue
            if TODO_MARKER_RE.match(val.strip()):
                violations.append(f"{path.name}[{key}]: contains unfinished scaffold TODO marker")

            # 2b. Zero printf-style placeholders (%s, %1$s, %d, ...)
            if contains_printf_placeholder(val):
                violations.append(f"{path.name}[{key}]: forbidden printf-style placeholder in {val!r}")

            # 2c. Exact named placeholder parity (and no translated placeholder identifiers)
            actual_phs, invalid_phs = extract_placeholders(val)
            expected_phs = en_placeholders[key]
            if invalid_phs:
                violations.append(
                    f"{path.name}[{key}]: invalid/translated placeholder name(s) {invalid_phs} (expected {sorted(expected_phs)})"
                )
            elif actual_phs != expected_phs:
                violations.append(
                    f"{path.name}[{key}]: placeholder mismatch: got {sorted(actual_phs)}, expected {sorted(expected_phs)}"
                )

            # 3. Anti-untranslated English copy-paste for long sentences (> 2 words)
            if not is_english:
                en_wc = non_technical_english_word_count(en_val)
                if en_wc > 2 and val.strip().lower() == en_val.strip().lower():
                    violations.append(
                        f"{path.name}[{key}]: untranslated English copy detected ({val!r})"
                    )

            # 4. Target Unicode script presence for non-Latin script locales
            if script_rule is not None:
                script_label, script_pattern = script_rule
                if not contains_target_script(val, script_pattern):
                    violations.append(
                        f"{path.name}[{key}]: missing required {script_label} script characters in {val!r}"
                    )

            # 5. Zero CJK leakage in all non-CJK locale packs
            if not is_cjk_allowed and contains_cjk(val):
                violations.append(
                    f"{path.name}[{key}]: CJK character leakage detected in non-CJK pack ({val!r})"
                )

            # 6. Zero cartoon / flag Emoji across all packs
            if contains_emoji(val):
                violations.append(
                    f"{path.name}[{key}]: forbidden cartoon/flag Emoji detected in {val!r}"
                )

    elapsed_ms = (time.perf_counter() - started) * 1000.0
    stats = {
        "manifest_locales": locale_count,
        "manifest_gzip_bytes": manifest_gz,
        "pack_count": len(pack_files),
        "keys_per_pack": len(en_keys),
        "max_pack_gzip_bytes": max_pack_gz,
        "max_pack_name": max_pack_name,
        "elapsed_ms": round(elapsed_ms, 2),
    }

    if not quiet:
        if violations:
            print(f"FAIL sync-locales ({len(violations)} violation(s) in {elapsed_ms:.1f} ms):", file=sys.stderr)
            for v in violations[:40]:
                print(f"  - {v}", file=sys.stderr)
            if len(violations) > 40:
                print(f"  ... and {len(violations) - 40} more", file=sys.stderr)
        else:
            print(
                f"PASS sync-locales: {stats['manifest_locales']} manifest locales "
                f"(manifest gzip {stats['manifest_gzip_bytes']} B < {MAX_MANIFEST_GZIP_BYTES} B), "
                f"{stats['pack_count']} packs x {stats['keys_per_pack']} keys, "
                f"max pack gzip {stats['max_pack_gzip_bytes']} B ({stats['max_pack_name']} < {MAX_PACK_GZIP_BYTES} B), "
                f"elapsed {stats['elapsed_ms']:.1f} ms"
            )

    return (1 if violations else 0), violations, stats


def _mutate_json(path: pathlib.Path, mutator: Any) -> None:
    data = json.loads(path.read_text(encoding="utf-8"))
    mutator(data)
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def run_selftest(source_locales_dir: pathlib.Path) -> int:
    """Run 7 negative mutation tests in temp directories and assert non-zero CLI exit codes."""
    started = time.perf_counter()
    script_path = pathlib.Path(__file__).resolve()

    # Positive control first: real locales directory must pass cleanly
    pos = subprocess.run(
        [sys.executable, str(script_path), "--check", "--locales-dir", str(source_locales_dir), "--no-registry-check"],
        capture_output=True,
        text=True,
        check=False,
    )
    if pos.returncode != 0:
        print(f"FAIL selftest positive baseline failed:\n{pos.stderr}", file=sys.stderr)
        return 1

    def m_missing_key(d: pathlib.Path) -> None:
        _mutate_json(d / "de.json", lambda obj: obj.pop("status.running"))

    def m_translated_placeholder(d: pathlib.Path) -> None:
        def fn(obj: Dict[str, str]) -> None:
            obj["status.running"] = obj["status.running"].replace("{mode}", "{modus}")
        _mutate_json(d / "de.json", fn)

    def m_printf_placeholder(d: pathlib.Path) -> None:
        def fn(obj: Dict[str, str]) -> None:
            obj["err.unauthorized"] = "Zugriff verweigert: %s"
        _mutate_json(d / "de.json", fn)

    def m_untranslated_english(d: pathlib.Path) -> None:
        en_obj = json.loads((d / "en.json").read_text(encoding="utf-8"))
        def fn(obj: Dict[str, str]) -> None:
            obj["err.unauthorized"] = en_obj["err.unauthorized"]
        _mutate_json(d / "fr.json", fn)

    def m_cjk_leak_in_non_cjk(d: pathlib.Path) -> None:
        def fn(obj: Dict[str, str]) -> None:
            obj["err.internal"] = obj["err.internal"] + " 错误"
        _mutate_json(d / "es.json", fn)

    def m_cartoon_emoji(d: pathlib.Path) -> None:
        def fn(obj: Dict[str, str]) -> None:
            obj["status.mode.direct"] = obj["status.mode.direct"] + " 🚀"
        _mutate_json(d / "ja.json", fn)

    def m_bad_zh_tw_fallback(d: pathlib.Path) -> None:
        def fn(obj: Dict[str, Any]) -> None:
            for item in obj["locales"]:
                if item["code"] == "zh-TW":
                    item["fallback"] = ["zh-Hans", "en"]
                    break
        _mutate_json(d / "manifest.json", fn)

    cases: List[Tuple[str, str, Any]] = [
        ("1_missing_key", "missing 1 key", m_missing_key),
        ("2_translated_placeholder", "placeholder mismatch", m_translated_placeholder),
        ("3_printf_placeholder", "printf-style placeholder", m_printf_placeholder),
        ("4_untranslated_english", "untranslated English copy", m_untranslated_english),
        ("5_cjk_leak_non_cjk", "CJK character leakage", m_cjk_leak_in_non_cjk),
        ("6_cartoon_emoji", "cartoon/flag Emoji", m_cartoon_emoji),
        ("7_bad_zh_tw_fallback", "zh-Hant", m_bad_zh_tw_fallback),
    ]

    failures: List[str] = []
    with tempfile.TemporaryDirectory(prefix="flx-i18n-selftest-") as tmp_root:
        tmp_base = pathlib.Path(tmp_root)
        for name, expected_snippet, mutator in cases:
            case_dir = tmp_base / name
            shutil.copytree(source_locales_dir, case_dir)
            mutator(case_dir)
            proc = subprocess.run(
                [sys.executable, str(script_path), "--check", "--locales-dir", str(case_dir), "--no-registry-check"],
                capture_output=True,
                text=True,
                check=False,
            )
            combined = proc.stdout + proc.stderr
            if proc.returncode == 0:
                failures.append(f"{name}: expected non-zero exit code, got 0")
            elif expected_snippet not in combined:
                failures.append(
                    f"{name}: exited {proc.returncode} but missing expected diagnostic {expected_snippet!r}; got: {combined.strip()}"
                )
            else:
                print(f"  [PASS] {name}: rejected with exit={proc.returncode} ({expected_snippet})")

    elapsed_ms = (time.perf_counter() - started) * 1000.0
    if failures:
        print("FAIL sync-locales.py --selftest:", file=sys.stderr)
        for f in failures:
            print(f"  - {f}", file=sys.stderr)
        return 1

    print(f"PASS sync-locales.py --selftest (7/7 negative mutation cases rejected, elapsed {elapsed_ms:.1f} ms)")
    return 0


def run_scaffold(bcp47: str, locales_dir: pathlib.Path, output_path: Optional[pathlib.Path]) -> int:
    """Generate a standard flat JSON translation skeleton for an on-demand locale."""
    manifest_path = locales_dir / "manifest.json"
    en_path = locales_dir / "en.json"
    if not manifest_path.is_file() or not en_path.is_file():
        print(f"ERROR: manifest.json and en.json must exist in {locales_dir}", file=sys.stderr)
        return 1

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    en_data = json.loads(en_path.read_text(encoding="utf-8"))

    # Match case-insensitively (also accepting POSIX underscore) against manifest
    normalized = bcp47.strip().replace("_", "-")
    matched_entry = None
    for item in manifest.get("locales", []):
        if item.get("code", "").lower() == normalized.lower():
            matched_entry = item
            break

    canonical = matched_entry["code"] if matched_entry else normalized
    if not re.match(r"^[A-Za-z]{2,3}(?:-[A-Za-z0-9]{2,8}){0,3}$", canonical):
        print(f"ERROR: invalid BCP-47 tag {bcp47!r}", file=sys.stderr)
        return 1

    skeleton: Dict[str, str] = {
        key: f"TODO({canonical}): {value}" for key, value in en_data.items()
    }
    rendered = json.dumps(skeleton, ensure_ascii=False, indent=2) + "\n"

    if output_path is not None:
        output_path.parent.mkdir(parents=True, exist_ok=True)
        output_path.write_text(rendered, encoding="utf-8")
        meta = (
            f" ({matched_entry['endonym']} / {matched_entry['english_name']}, dir={matched_entry['dir']})"
            if matched_entry
            else " (custom BCP-47 tag)"
        )
        print(f"Wrote scaffold for {canonical}{meta} ({len(skeleton)} keys) to {output_path}")
    else:
        sys.stdout.write(rendered)
        if matched_entry:
            print(
                f"# Scaffolded {canonical} ({matched_entry['endonym']} / {matched_entry['english_name']}, "
                f"dir={matched_entry['dir']}, fallback={matched_entry['fallback']}). "
                f"Save with --output locales/{canonical}.json and replace all TODO({canonical}): prefixes.",
                file=sys.stderr,
            )
    return 0


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Millisecond global locale pack & manifest sync gate for flx."
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--check",
        action="store_true",
        help="Validate locales/manifest.json and all locale JSON packs (default).",
    )
    mode.add_argument(
        "--selftest",
        action="store_true",
        help="Run 7 negative mutation tests in temporary directories and assert non-zero exit codes.",
    )
    mode.add_argument(
        "--scaffold",
        metavar="BCP47",
        help="Generate a standard JSON translation skeleton for any BCP-47 locale.",
    )
    parser.add_argument(
        "--locales-dir",
        type=pathlib.Path,
        default=DEFAULT_LOCALES_DIR,
        help="Directory containing manifest.json and <bcp47>.json packs.",
    )
    parser.add_argument(
        "--output",
        type=pathlib.Path,
        default=None,
        help="Output path for --scaffold (defaults to stdout).",
    )
    parser.add_argument(
        "--no-registry-check",
        action="store_true",
        help="Skip cross-checking manifest.json against crates/flx-i18n/src/registry_data.rs.",
    )
    return parser


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)

    if args.selftest:
        return run_selftest(args.locales_dir)
    if args.scaffold:
        return run_scaffold(args.scaffold, args.locales_dir, args.output)

    registry_path = None if args.no_registry_check else DEFAULT_REGISTRY_RS
    rc, _, _ = check_locales(args.locales_dir, registry_rs_path=registry_path)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
