#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Pack clients/macos/scripts/ui-copy-6locales.json into UiCopyCatalogBlob.swift.

Eliminates 6x duplicated key literals and Swift dictionary-literal builder codegen
while preserving 100% identical 6-locale strings and wave key sets.
"""
import base64
import json
import lzma
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "scripts" / "ui-copy-6locales.json"
V1_SRC = ROOT / "scripts" / "v1-copy-12locales.json"
TABLES_SRC = ROOT / "scripts" / "static-tables.json"
BRAND_BLOB = ROOT / "scripts" / "brand-icons-mono.lzma"
OUT = ROOT / "Sources" / "FlxCopyBlob" / "FlxCopyBlob.c"
LOCALES = ["en", "de", "zh-Hans", "zh-Hant", "ja", "ar"]
EXTENDED_LOCALES = ["fr", "es", "pt", "ko", "ru", "hi"]
PACK_LOCALE_ORDER = ["en", "de", "fr", "es", "pt", "zh-Hans", "zh-Hant", "ja", "ko", "ru", "ar", "hi"]


def _format_c_bytes(data: bytes) -> list[str]:
    return ["    " + ",".join(str(b) for b in data[i:i + 24]) + "," for i in range(0, len(data), 24)]


def main() -> int:
    data = json.loads(SRC.read_text(encoding="utf-8"))
    entries = data["entries"]
    waves = data["waves"]
    keys = sorted(entries.keys())

    for k in keys:
        row = entries[k]
        for loc in LOCALES:
            if loc not in row or not isinstance(row[loc], str):
                print(f"FAIL: missing {loc} for key {k}", file=sys.stderr)
                return 1

    key_idx = {k: i for i, k in enumerate(keys)}
    tables = {loc: [entries[k][loc] for k in keys] for loc in LOCALES}
    for loc in EXTENDED_LOCALES:
        vals = [entries[k].get(loc, "") if isinstance(entries[k].get(loc), str) else "" for k in keys]
        if any(vals):
            tables[loc] = vals

    # Compact lossless unit-separator UTF-8 table with prefix-delta keys and language-family locale order
    for k in keys:
        if "\x1e" in k or "\x1f" in k:
            print(f"FAIL: control separator in key {k}", file=sys.stderr)
            return 1
    packed_keys, prev_k = [], ""
    for k in keys:
        c = 0
        while c < len(prev_k) and c < len(k) and prev_k[c] == k[c]:
            c += 1
        packed_keys.append(f"{c}:{k[c:]}" if c >= 3 else k)
        prev_k = k
    parts = ["\x1f".join(packed_keys)]
    ordered_locs = [loc for loc in PACK_LOCALE_ORDER if loc in tables] + [loc for loc in tables if loc not in PACK_LOCALE_ORDER]
    for loc in ordered_locs:
        vals = tables[loc]
        for v in vals:
            if "\x1e" in v or "\x1f" in v:
                print(f"FAIL: control separator in {loc} copy", file=sys.stderr)
                return 1
        parts.append(loc + "\x1f" + "\x1f".join(vals))
    static_tables = json.loads(TABLES_SRC.read_text(encoding="utf-8")) if TABLES_SRC.is_file() else []
    payload_str = "\x1e".join(parts)
    if static_tables:
        payload_str += "\x1d" + "\x1f".join(static_tables)
    v1_key_count = 0
    if V1_SRC.is_file():
        v1_data = json.loads(V1_SRC.read_text(encoding="utf-8"))
        v1_entries = v1_data["entries"]
        v1_keys = sorted(v1_entries.keys())
        v1_key_count = len(v1_keys)
        v1_locs = [loc for loc in ["en", "de", "fr", "es", "pt", "zh-TW", "ja", "ko", "ru", "ar", "hi"] if loc in v1_data["locales"]]
        v1_parts = ["\x1f".join(v1_keys)]
        for loc in v1_locs:
            vals = [v1_entries[k][loc] for k in v1_keys]
            for v in vals:
                if "\x1c" in v or "\x1d" in v or "\x1e" in v or "\x1f" in v:
                    print(f"FAIL: control separator in V1 {loc} copy", file=sys.stderr)
                    return 1
            v1_parts.append(loc + "\x1f" + "\x1f".join(vals))
        payload_str += "\x1c" + "\x1e".join(v1_parts)
    raw = payload_str.encode("utf-8")
    lzma_filters = [{
        "id": lzma.FILTER_LZMA2,
        "preset": 9 | lzma.PRESET_EXTREME,
        "lc": 2,
        "lp": 0,
        "pb": 0,
        "nice_len": 273,
        "mf": lzma.MF_BT4,
    }]
    compressed = lzma.compress(raw, format=lzma.FORMAT_XZ, check=lzma.CHECK_NONE, filters=lzma_filters)

    wave_lines = [
        f"{w}\x1f" + ",".join(str(key_idx[k]) for k in sorted(ks) if k in key_idx)
        for w, ks in sorted(waves.items())
        if w != "base"
    ]
    waves_raw = "\x1e".join(wave_lines).encode("utf-8")
    waves_compressed = lzma.compress(waves_raw, format=lzma.FORMAT_XZ, filters=lzma_filters)

    rows = _format_c_bytes(compressed)
    wave_rows = _format_c_bytes(waves_compressed)
    brand_bytes = BRAND_BLOB.read_bytes() if BRAND_BLOB.is_file() else b""
    brand_rows = _format_c_bytes(brand_bytes) if brand_bytes else ["    0,"]

    lines = [
        "// SPDX-License-Identifier: Apache-2.0",
        "// Auto-generated from ui-copy-6locales.json, v1-copy-12locales.json & brand-icons-mono.lzma via scripts/pack-ui-copy.py",
        "// Brand vectors: verbatim upstream @lobehub/icons-static-svg@1.107.0 (MIT).",
        '#include "FlxCopyBlob.h"',
        "",
        "static const uint8_t kFlxUiCopyLzma[] = {",
        *rows,
        "};",
        "const uint8_t *flx_ui_copy_lzma_ptr(void) { return kFlxUiCopyLzma; }",
        f"size_t flx_ui_copy_lzma_len(void) {{ return {len(compressed)}; }}",
        "",
        "static const uint8_t kFlxUiCopyWavesLzma[] = {",
        *wave_rows,
        "};",
        "const uint8_t *flx_ui_copy_waves_lzma_ptr(void) { return kFlxUiCopyWavesLzma; }",
        f"size_t flx_ui_copy_waves_lzma_len(void) {{ return {len(waves_compressed)}; }}",
        "",
        "static const uint8_t kFlxBrandIconsLzma[] = {",
        *brand_rows,
        "};",
        "const uint8_t *flx_brand_icons_lzma_ptr(void) { return kFlxBrandIconsLzma; }",
        f"size_t flx_brand_icons_lzma_len(void) {{ return {len(brand_bytes)}; }}",
        "",
    ]
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text("\n".join(lines), encoding="utf-8")

    # Emit compact compile-time integer UI copy IDs (<= 300 lines, 0 runtime metadata/cstring overhead)
    ids_out = ROOT / "Sources" / "FlxClientCore" / "UiCopyIds.swift"
    id_defs = [f"public static let {k.replace('.', '_').replace('-', '_')}: Int = {i}" for i, k in enumerate(keys)]
    id_lines = [
        "// SPDX-License-Identifier: Apache-2.0",
        "// Auto-generated from ui-copy-6locales.json via scripts/pack-ui-copy.py",
        "public enum _Uk {",
    ]
    for i in range(0, len(id_defs), 5):
        id_lines.append("    " + "; ".join(id_defs[i:i + 5]))
    id_lines.append("}")
    id_lines.append("")
    ids_out.write_text("\n".join(id_lines), encoding="utf-8")

    print(f"Packed {len(keys)} UI keys + {v1_key_count} V1 keys x 12 locales: {len(raw):,} B -> {len(compressed):,} B (+ {len(waves_compressed):,} B waves + {len(brand_bytes):,} B brands, {len(id_lines)}L UiCopyIds.swift)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
