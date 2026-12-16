#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Builds and verifies the real macOS Safari Web Extension bundle (`FlxSafariExtension.appex`),
# compiling `SafariWebExtensionHandler.swift` into a native arm64 Mach-O App Extension binary
# (`_NSExtensionMain`) and reusing canonical `src/`, `popup/`, and `icons/` with zero code fork.
#
# Usage:
#   bash clients/browser-extension/safari/build-safari-extension.sh [--out <path.appex>] [--minify]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
REPO_ROOT="$(cd "${EXT_DIR}/../.." && pwd)"
OUT_APPEX="${EXT_DIR}/dist/safari/FlxSafariExtension.appex"
MINIFY=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out)
      OUT_APPEX="$2"
      shift 2
      ;;
    --minify)
      MINIFY=1
      shift
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

CONTENTS="${OUT_APPEX}/Contents"
RESOURCES="${CONTENTS}/Resources"
MACOS_DIR="${CONTENTS}/MacOS"
BIN_PATH="${MACOS_DIR}/FlxSafariExtension"
SDK_PATH="$(xcrun --show-sdk-path)"

echo "==> [1/4] Validating Safari Info.plist"
plutil -lint "${SCRIPT_DIR}/Info.plist" >/dev/null
plutil -lint "${SCRIPT_DIR}/Info.plist.template" >/dev/null

echo "==> [2/4] Compiling native Mach-O FlxSafariExtension App Extension binary"
rm -rf "${OUT_APPEX}"
mkdir -p "${MACOS_DIR}" "${RESOURCES}"

swiftc \
  -target arm64-apple-macosx14.0 \
  -sdk "${SDK_PATH}" \
  -parse-as-library \
  -application-extension \
  -whole-module-optimization \
  -Osize \
  -gnone \
  -file-prefix-map "${REPO_ROOT}=." \
  -lto=llvm-full \
  -Xfrontend -enable-layout-string-value-witnesses \
  -Xfrontend -disable-generic-metadata-prespecialization \
  -Xfrontend -disable-reflection-names \
  -Xfrontend -mergeable-traps \
  -module-name FlxSafariExtension \
  -framework Foundation \
  -framework SafariServices \
  "${SCRIPT_DIR}/SafariWebExtensionHandler.swift" \
  -Xlinker -e -Xlinker _NSExtensionMain \
  -Xlinker -dead_strip \
  -Xlinker -dead_strip_dylibs \
  -Xlinker -no_function_starts \
  -Xlinker -no_data_in_code_info \
  -Xlinker -mllvm -Xlinker -enable-machine-outliner=always \
  -Xlinker -mllvm -Xlinker -enable-merge-functions \
  -o "${BIN_PATH}"

chmod 755 "${BIN_PATH}"
strip "${BIN_PATH}"

FILE_INFO="$(file "${BIN_PATH}")"
if [[ "${FILE_INFO}" != *"Mach-O 64-bit executable"* ]]; then
  echo "FAIL: ${BIN_PATH} is not a Mach-O 64-bit executable: ${FILE_INFO}" >&2
  exit 1
fi
if ! otool -ov "${BIN_PATH}" | grep -F "SafariWebExtensionHandler" >/dev/null; then
  echo "FAIL: ${BIN_PATH} missing ObjC class SafariWebExtensionHandler!" >&2
  exit 1
fi
TEXT_SIZE="$(size -m "${BIN_PATH}" | awk '/Section __text:/{print $3; exit}')"
if [[ -z "${TEXT_SIZE}" || "${TEXT_SIZE}" -le 0 ]]; then
  echo "FAIL: ${BIN_PATH} has empty __text section (handler was dead-stripped)!" >&2
  exit 1
fi

echo "==> [3/4] Assembling zero-fork Safari Web Extension Resources (minify=${MINIFY})"
cp "${SCRIPT_DIR}/Info.plist" "${CONTENTS}/Info.plist"

if [[ "${MINIFY}" -eq 1 ]]; then
  python3 - "${EXT_DIR}" "${RESOURCES}" <<'PY'
import json, re, struct, subprocess, sys, zlib
from pathlib import Path

ext_dir = Path(sys.argv[1])
res_dir = Path(sys.argv[2])

def minify_js(src: str) -> str:
    tokens = []
    i, n = 0, len(src)
    def is_id(ch: str) -> bool:
        return ch.isalnum() or ch in ("_", "$")
    prev_tok = ""
    while i < n:
        c = src[i]
        if c in ('"', "'", "`"):
            q = c
            start = i
            i += 1
            while i < n:
                ch = src[i]
                if ch == "\\" and i + 1 < n:
                    i += 2
                    continue
                if ch == q:
                    i += 1
                    break
                i += 1
            tok = src[start:i]
            tokens.append(("STR", tok))
            prev_tok = tok
            continue
        if c == "/" and i + 1 < n and src[i + 1] == "/":
            i += 2
            while i < n and src[i] != "\n":
                i += 1
            continue
        if c == "/" and i + 1 < n and src[i + 1] == "*":
            i += 2
            while i + 1 < n and not (src[i] == "*" and src[i + 1] == "/"):
                i += 1
            i += 2
            continue
        if c == "/" and prev_tok in ("", "(", ",", "=", ":", "[", "!", "&", "|", "&&", "||", "?", "{", "}", ";", "\n", "return", "case", "typeof", "in", "of"):
            start = i
            i += 1
            in_cls = False
            while i < n:
                ch = src[i]
                if ch == "\\" and i + 1 < n:
                    i += 2
                    continue
                if ch == "[":
                    in_cls = True
                elif ch == "]":
                    in_cls = False
                elif ch == "/" and not in_cls:
                    i += 1
                    while i < n and src[i].isalpha():
                        i += 1
                    break
                i += 1
            tok = src[start:i]
            tokens.append(("REG", tok))
            prev_tok = tok
            continue
        if c in ("\n", "\r"):
            i += 1
            if tokens and tokens[-1][0] != "NL":
                tokens.append(("NL", "\n"))
            continue
        if c in (" ", "\t"):
            i += 1
            continue
        if is_id(c):
            start = i
            i += 1
            while i < n and is_id(src[i]):
                i += 1
            tok = src[start:i]
            tokens.append(("ID", tok))
            prev_tok = tok
            continue
        for op in ("===", "!==", ">>>", "&&", "||", "<=", ">=", "==", "!=", "++", "--", "+=", "-=", "*=", "/=", "<<", ">>", "=>"):
            if src.startswith(op, i):
                tokens.append(("OP", op))
                prev_tok = op
                i += len(op)
                break
        else:
            tokens.append(("OP", c))
            prev_tok = c
            i += 1

    no_asi_after = {"{", ",", ";", "(", "[", ":", "?", "&&", "||", "=", "==", "===", "!=", "!==", "<=", ">=", "<", ">", "+=", "-=", "*=", "/=", "=>"}
    no_asi_before = {"}", ")", "]", ",", ";", ":", ".", "?", "&&", "||"}
    out = []
    pk, pv = "", ""
    for idx, (kind, val) in enumerate(tokens):
        if kind == "NL":
            nxt = tokens[idx + 1] if idx + 1 < len(tokens) else ("", "")
            if pv in no_asi_after or nxt[1] in no_asi_before:
                continue
            if pk and pk != "NL":
                out.append("\n")
                pk, pv = "NL", "\n"
            continue
        if (pk == "ID" and kind == "ID") or (pv in ("+", "++") and val in ("+", "++")) or (pv in ("-", "--") and val in ("-", "--")) or (pv == "in" and kind == "STR") or (pk == "ID" and val == "in"):
            out.append(" ")
        out.append(val)
        pk, pv = kind, val
    return re.sub(r";\}", "}", re.sub(r"\}\n(else|catch|finally|while|[)\],;:}])", r"}\1", re.sub(r";\n", ";", "".join(out)))).strip() + "\n"

def minify_css(src: str) -> str:
    s = re.sub(r"/\*[\s\S]*?\*/", "", src)
    s = re.sub(r"\s+", " ", s)
    s = re.sub(r"\s*([{:;,}>+~])\s*", r"\1", s)
    s = re.sub(r";\}", "}", s)
    s = re.sub(r"\b0(?:px|em|rem|%)\b", "0", s)
    return s.strip() + "\n"

def minify_html(src: str) -> str:
    s = re.sub(r"<!--[\s\S]*?-->", "", src)
    s = re.sub(r"(<script\b[^>]*>)([\s\S]*?)(</script>)", lambda m: m.group(1) + (minify_js(m.group(2)).strip() if m.group(2).strip() else "") + m.group(3), s)
    lines = [ln.strip() for ln in s.splitlines() if ln.strip()]
    return "\n".join(lines) + "\n"

def recompress_png(raw: bytes) -> bytes:
    if raw[:8] != b"\x89PNG\r\n\x1a\n":
        return raw
    pos, ihdr, idat = 8, None, []
    while pos < len(raw):
        length = struct.unpack(">I", raw[pos:pos + 4])[0]
        ctype, cdata = raw[pos + 4:pos + 8], raw[pos + 8:pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            ihdr = cdata
        elif ctype == b"IDAT":
            idat.append(cdata)
    if ihdr is None:
        return raw
    w, h, bpp, ctype, comp, flt, ilace = struct.unpack(">IIBBBBB", ihdr)
    dec = zlib.decompress(b"".join(idat))
    best = raw
    if bpp == 8 and ctype == 6 and comp == 0 and flt == 0 and ilace == 0:
        stride = w * 4
        rows, prev, idx = [], bytearray(stride), 0
        for _ in range(h):
            ft = dec[idx]; idx += 1
            row = bytearray(dec[idx:idx + stride]); idx += stride
            if ft == 1:
                for i in range(4, stride): row[i] = (row[i] + row[i - 4]) & 0xFF
            elif ft == 2:
                for i in range(stride): row[i] = (row[i] + prev[i]) & 0xFF
            elif ft == 3:
                for i in range(stride):
                    a = row[i - 4] if i >= 4 else 0
                    row[i] = (row[i] + ((a + prev[i]) >> 1)) & 0xFF
            elif ft == 4:
                for i in range(stride):
                    a = row[i - 4] if i >= 4 else 0; b = prev[i]; c = prev[i - 4] if i >= 4 else 0
                    p = a + b - c; pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                    pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                    row[i] = (row[i] + pr) & 0xFF
            rows.append(row); prev = row
        if all(row[4 * x] == row[4 * x + 1] == row[4 * x + 2] for row in rows for x in range(w)):
            ga_rows = []
            for row in rows:
                ga = bytearray(w * 2)
                for x in range(w):
                    ga[2 * x] = row[4 * x]; ga[2 * x + 1] = row[4 * x + 3]
                ga_rows.append(ga)
            new_ihdr = struct.pack(">IIBBBBB", w, h, 8, 4, 0, 0, 0)
            ga_stride = w * 2
            for mode in (0, 1, 2, 3, 4, "heur"):
                buf = bytearray()
                prev_ga = bytearray(ga_stride)
                for ga in ga_rows:
                    cands = []
                    for f in ([mode] if isinstance(mode, int) else [0, 1, 2, 3, 4]):
                        r = bytearray(ga_stride)
                        if f == 0: r[:] = ga
                        elif f == 1:
                            for i in range(ga_stride): r[i] = (ga[i] - (ga[i - 2] if i >= 2 else 0)) & 0xFF
                        elif f == 2:
                            for i in range(ga_stride): r[i] = (ga[i] - prev_ga[i]) & 0xFF
                        elif f == 3:
                            for i in range(ga_stride):
                                a = ga[i - 2] if i >= 2 else 0
                                r[i] = (ga[i] - ((a + prev_ga[i]) >> 1)) & 0xFF
                        elif f == 4:
                            for i in range(ga_stride):
                                a = ga[i - 2] if i >= 2 else 0; b = prev_ga[i]; c = prev_ga[i - 2] if i >= 2 else 0
                                pv = a + b - c; pa, pb, pc = abs(pv - a), abs(pv - b), abs(pv - c)
                                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                                r[i] = (ga[i] - pr) & 0xFF
                        cands.append((sum(x if x < 128 else 256 - x for x in r), f, r))
                    _, bf, br = min(cands, key=lambda t: t[0])
                    buf.append(bf); buf.extend(br); prev_ga = ga
                for strat in (zlib.Z_DEFAULT_STRATEGY, zlib.Z_FILTERED):
                    co = zlib.compressobj(9, zlib.DEFLATED, 15, 9, strat)
                    idat_c = co.compress(bytes(buf)) + co.flush()
                    out = bytearray(b"\x89PNG\r\n\x1a\n")
                    for ct, cd in [(b"IHDR", new_ihdr), (b"IDAT", idat_c), (b"IEND", b"")]:
                        out += struct.pack(">I", len(cd)) + ct + cd + struct.pack(">I", zlib.crc32(ct + cd) & 0xFFFFFFFF)
                    if len(out) < len(best):
                        best = bytes(out)
    out = bytearray(b"\x89PNG\r\n\x1a\n")
    for ct, cd in [(b"IHDR", ihdr), (b"IDAT", zlib.compress(dec, level=9)), (b"IEND", b"")]:
        out += struct.pack(">I", len(cd)) + ct + cd + struct.pack(">I", zlib.crc32(ct + cd) & 0xFFFFFFFF)
    return bytes(out) if len(out) < len(best) else best

# Compact manifest.json (strictly lossless JSON)
manifest = json.loads((ext_dir / "manifest.chrome.json").read_text(encoding="utf-8"))
(res_dir / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")

# Popup & src files (losslessly minified + syntax-verified)
(res_dir / "popup").mkdir(parents=True, exist_ok=True)
(res_dir / "src").mkdir(parents=True, exist_ok=True)
(res_dir / "icons").mkdir(parents=True, exist_ok=True)

(res_dir / "popup/popup.html").write_text(minify_html((ext_dir / "popup/popup.html").read_text(encoding="utf-8")), encoding="utf-8")
(res_dir / "popup/popup.css").write_text(minify_css((ext_dir / "popup/popup.css").read_text(encoding="utf-8")), encoding="utf-8")

for rel in ["popup/popup.js", "src/background.js", "src/i18n.js", "src/icons.js", "src/rpc-adapter.js", "src/tab-router.js"]:
    dst = res_dir / rel
    raw_js = (ext_dir / rel).read_text(encoding="utf-8")
    if rel == "src/i18n.js":
        # Lossless 5-locale DICTS key deduplication & UTF-8 literal normalization (verified with deepStrictEqual)
        raw_js = subprocess.check_output(
            [
                "node",
                "-e",
                """
const fs = require('fs');
const vm = require('vm');
const assert = require('assert');
const src = fs.readFileSync(process.argv[1], 'utf8');
const m = src.match(/var DICTS = \\{[\\s\\S]*?\\n  \\};/);
if (!m) { process.stdout.write(src); process.exit(0); }
const c1 = {};
vm.runInNewContext(m[0] + '; this.DICTS = DICTS;', c1);
const dicts = c1.DICTS;
const locales = Object.keys(dicts);
const allKeys = Array.from(new Set(locales.flatMap(l => Object.keys(dicts[l]))));
const fullLocs = {};
const sparseLocs = {};
for (const loc of locales) {
  const d = dicts[loc];
  const present = allKeys.filter(k => Object.prototype.hasOwnProperty.call(d, k));
  if (present.length * 2 >= allKeys.length) {
    fullLocs[loc] = allKeys.map(k => Object.prototype.hasOwnProperty.call(d, k) ? d[k] : null);
  } else {
    sparseLocs[loc] = d;
  }
}
const packedJs =
  'var DICTS=(function(k,f,s){var d={},l,a,o,i;for(l in f){a=f[l];o={};for(i=0;i<k.length;i++)if(a[i]!==null)o[k[i]]=a[i];d[l]=o;}for(l in s)d[l]=s[l];return d;})(' +
  JSON.stringify(allKeys) + ',' + JSON.stringify(fullLocs) + ',' + JSON.stringify(sparseLocs) + ');';
const c2 = {};
vm.runInNewContext(packedJs + '; this.DICTS = DICTS;', c2);
assert.deepStrictEqual(JSON.parse(JSON.stringify(c2.DICTS)), JSON.parse(JSON.stringify(c1.DICTS)));
let out = src.slice(0, m.index) + packedJs + src.slice(m.index + m[0].length);
const gm = out.match(/var GLOBAL_LANGUAGES = \\[[\\s\\S]*?\\n  \\];/);
if (gm) {
  const g1 = {};
  vm.runInNewContext(gm[0] + '; this.G = GLOBAL_LANGUAGES;', g1);
  const gPack = 'var GLOBAL_LANGUAGES=' + JSON.stringify(g1.G) + ';';
  const g2 = {};
  vm.runInNewContext(gPack + '; this.G = GLOBAL_LANGUAGES;', g2);
  assert.deepStrictEqual(JSON.parse(JSON.stringify(g2.G)), JSON.parse(JSON.stringify(g1.G)));
  out = out.slice(0, gm.index) + gPack + out.slice(gm.index + gm[0].length);
}
process.stdout.write(out);
""",
                str(ext_dir / rel),
            ],
            text=True,
        )
    dst.write_text(minify_js(raw_js), encoding="utf-8")
    r = subprocess.run(["node", "--check", str(dst)], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"Minified JS syntax check failed for {rel}: {r.stderr.strip()}")

# Referenced icons only (zero unused bloat)
for icon_name in ["icon-16.png", "icon-32.png", "icon-48.png", "icon-128.png"]:
    (res_dir / "icons" / icon_name).write_bytes(recompress_png((ext_dir / "icons" / icon_name).read_bytes()))
svg_min = re.sub(r"\s+", " ", (ext_dir / "icons/favicon.svg").read_text(encoding="utf-8")).replace("> <", "><").strip()
(res_dir / "icons/favicon.svg").write_text(svg_min, encoding="utf-8")
PY
else
  cp "${EXT_DIR}/manifest.chrome.json" "${RESOURCES}/manifest.json"
  cp -R "${EXT_DIR}/icons" "${RESOURCES}/icons"
  cp -R "${EXT_DIR}/popup" "${RESOURCES}/popup"
  cp -R "${EXT_DIR}/src" "${RESOURCES}/src"
fi

echo "==> [4/4] Verifying Safari Web Extension integrity"
if [[ "${MINIFY}" -eq 0 ]]; then
  for rel in \
    "popup/popup.html" \
    "popup/popup.css" \
    "popup/popup.js" \
    "src/background.js" \
    "src/i18n.js" \
    "src/icons.js" \
    "src/rpc-adapter.js" \
    "src/tab-router.js" \
    "icons/icon-128.svg"; do
    cmp -s "${EXT_DIR}/${rel}" "${RESOURCES}/${rel}" || {
      echo "FAIL: Safari resource diverged from canonical ${rel}" >&2
      exit 1
    }
  done
else
  for rel in \
    "manifest.json" \
    "popup/popup.html" \
    "popup/popup.css" \
    "popup/popup.js" \
    "src/background.js" \
    "src/i18n.js" \
    "src/icons.js" \
    "src/rpc-adapter.js" \
    "src/tab-router.js" \
    "icons/icon-16.png" \
    "icons/icon-32.png" \
    "icons/icon-48.png" \
    "icons/icon-128.png" \
    "icons/favicon.svg"; do
    [[ -s "${RESOURCES}/${rel}" ]] || {
      echo "FAIL: Missing minified Safari resource ${rel}" >&2
      exit 1
    }
  done
fi

plutil -lint "${CONTENTS}/Info.plist" >/dev/null
BIN_BYTES="$(stat -f%z "${BIN_PATH}")"
TOTAL_BYTES="$(python3 - "${OUT_APPEX}" <<'PY'
import sys
from pathlib import Path
root = Path(sys.argv[1])
print(sum(p.stat().st_size for p in root.rglob("*") if p.is_file() and not p.is_symlink()))
PY
)"
echo "PASS Safari Web Extension built & verified: ${OUT_APPEX} (Mach-O ${BIN_BYTES} B, total ${TOTAL_BYTES} B, __text=${TEXT_SIZE} B)"
