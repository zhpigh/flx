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
BRAND_BLOB = ROOT / "scripts" / "brand-icons-mono.lzma"
OUT = ROOT / "Sources" / "FlxCopyBlob" / "FlxCopyBlob.c"
LOCALES = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
EXTENDED_LOCALES = ["ko", "fr", "es", "pt", "ru", "hi"]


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
    packed = {
        "k": keys,
        "w": {
            w: [key_idx[k] for k in sorted(ks) if k in key_idx]
            for w, ks in waves.items()
            if w != "base"
        },
        "t": tables,
    }
    raw = json.dumps(packed, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    compressed = lzma.compress(raw, preset=9)

    rows = _format_c_bytes(compressed)
    brand_bytes = BRAND_BLOB.read_bytes() if BRAND_BLOB.is_file() else b""
    brand_rows = _format_c_bytes(brand_bytes) if brand_bytes else ["    0,"]
    lines = [
        "// SPDX-License-Identifier: Apache-2.0",
        "// Auto-generated from ui-copy-6locales.json & brand-icons-mono.lzma via scripts/pack-ui-copy.py",
        "// Brand vectors: verbatim upstream @lobehub/icons-static-svg@1.107.0 (MIT).",
        '#include "FlxCopyBlob.h"',
        "",
        "static const uint8_t kFlxUiCopyLzma[] = {",
        *rows,
        "};",
        "const uint8_t *flx_ui_copy_lzma_ptr(void) { return kFlxUiCopyLzma; }",
        f"size_t flx_ui_copy_lzma_len(void) {{ return {len(compressed)}; }}",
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
    print(f"Packed {len(keys)} keys x {len(tables)} locales: {len(raw):,} B -> {len(compressed):,} B + {len(brand_bytes):,} B brands")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
