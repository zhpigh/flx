#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Wave 9 All-in-One (<= 5 MB) Native macOS flx.app — Lean Build, Strip, Codesign,
# Real GUI Startup/RSS Benchmark, Swift <-> Rust Cross-Process UDS E2E & Static Gate Script
#
# Usage:
#   bash clients/macos/scripts/build-and-verify-macos.sh [--keep-artifacts] [--render-evidence]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MACOS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$MACOS_DIR/../.." && pwd)"
DIST_DIR="$MACOS_DIR/dist"
APP_BUNDLE="$DIST_DIR/flx.app"
EVIDENCE_DIR="$MACOS_DIR/evidence"

KEEP_ARTIFACTS=0
RENDER_EVIDENCE=0
for arg in "$@"; do
    case "$arg" in
        --keep-artifacts) KEEP_ARTIFACTS=1 ;;
        --render-evidence) RENDER_EVIDENCE=1 ;;
        *)
            echo "Unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

MAX_SINGLE_BINARY_BYTES=$((4 * 1024 * 1024))
MAX_APP_BUNDLE_BYTES=6291456 # 6.000 MiB permanent ratchet lock (6 * 1024 * 1024; Wave 85B locked, matches scripts/perf-ratchet.sh)
MAX_EVIDENCE_TOTAL_BYTES=$((900 * 1024))
MAX_SOURCE_LINES=400

cleanup() {
    if [[ "$KEEP_ARTIFACTS" -ne 1 ]]; then
        rm -rf "$DIST_DIR" "$MACOS_DIR/.build"
    fi
}
trap cleanup EXIT

echo "=== [1/7] Build Real Rust flxctl release-cli Binary (CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}) ==="
(
    cd "$REPO_ROOT"
    RUSTFLAGS="$(bash scripts/release-cli-flags.sh "$REPO_ROOT")" \
        CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" \
        cargo build --profile release-cli -p flx-cli --bin flxctl
)
FLXCTL_BIN="$REPO_ROOT/target/release-cli/flxctl"
if [[ ! -x "$FLXCTL_BIN" ]]; then
    echo "FAIL: release-cli flxctl binary not found at $FLXCTL_BIN" >&2
    exit 1
fi

echo ""
echo "=== [2/7] Build Native SwiftUI FlxMacApp Lean Release Binary (swiftc -Osize -lto=llvm-full -experimental-hermetic-seal-at-link) ==="
swift --version
LTO_STAGE="$MACOS_DIR/.build/release-lto"
rm -rf "$LTO_STAGE"
mkdir -p "$LTO_STAGE"
cat > "$LTO_STAGE/module.modulemap" <<EOF
module FlxCopyBlob {
    header "$MACOS_DIR/Sources/FlxCopyBlob/include/FlxCopyBlob.h"
    export *
}
EOF
SDK_PATH="$(xcrun --show-sdk-path)"
cc -Oz -flto=full -target arm64-apple-macosx14.0 -isysroot "$SDK_PATH" \
    -I "$MACOS_DIR/Sources/FlxCopyBlob/include" \
    -c "$MACOS_DIR/Sources/FlxCopyBlob/FlxCopyBlob.c" \
    -o "$LTO_STAGE/FlxCopyBlob.o"

SWIFT_LTO_FLAGS=(
    -target arm64-apple-macosx14.0
    -sdk "$SDK_PATH"
    -parse-as-library
    -whole-module-optimization
    -Osize
    -D FLX_LEAN_RELEASE
    -gnone
    -file-prefix-map "$REPO_ROOT=."
    -lto=llvm-full
    -experimental-hermetic-seal-at-link
    -Xfrontend -internalize-at-link
    -Xfrontend -conditional-runtime-records
    -Xfrontend -enable-layout-string-value-witnesses
    -Xfrontend -enable-layout-string-value-witnesses-instantiation
    -Xfrontend -enable-llvm-vfe
    -Xfrontend -enable-llvm-wme
    -Xfrontend -disable-generic-metadata-prespecialization
    -Xfrontend -disable-reflection-names
    -Xfrontend -disable-async-frame-pointer-all
    -Xfrontend -disable-async-frame-push-pop-metadata
    -Xfrontend -mergeable-traps
    -Xfrontend -sil-inline-threshold -Xfrontend 10
    -Xfrontend -sil-inline-caller-benefit-reduction-factor -Xfrontend 8
    -Xfrontend -disable-concrete-type-metadata-mangled-name-accessors
    -Xfrontend -disable-force-load-symbols
    -Xfrontend -disable-autolinking-runtime-compatibility-concurrency
    -Xfrontend -disable-autolinking-runtime-compatibility-dynamic-replacements
    -Xfrontend -disable-emit-generic-class-ro_t-list
    -Xfrontend -disable-emit-type-malloc-for-coro-frame
    -Xfrontend -enable-experimental-async-demotion
    -Xfrontend -enable-callee-allocated-coro-abi
    -Xcc -fmodule-map-file="$LTO_STAGE/module.modulemap"
    -Xcc -I -Xcc "$MACOS_DIR/Sources/FlxCopyBlob/include"
)

swiftc "${SWIFT_LTO_FLAGS[@]}" \
    -module-name FlxClientCore \
    -emit-module -emit-module-path "$LTO_STAGE/FlxClientCore.swiftmodule" \
    -c "$MACOS_DIR"/Sources/FlxClientCore/*.swift \
    -o "$LTO_STAGE/FlxClientCore.o"

swiftc "${SWIFT_LTO_FLAGS[@]}" \
    -module-name FlxMacApp \
    -I "$LTO_STAGE" \
    -c "$MACOS_DIR"/Sources/FlxMacApp/*.swift \
    -o "$LTO_STAGE/FlxMacApp.o"

MACAPP_BIN="$LTO_STAGE/FlxMacApp"
swiftc -target arm64-apple-macosx14.0 -sdk "$SDK_PATH" -Osize -lto=llvm-full \
    "$LTO_STAGE/FlxCopyBlob.o" "$LTO_STAGE/FlxClientCore.o" "$LTO_STAGE/FlxMacApp.o" \
    -Xlinker -dead_strip \
    -Xlinker -dead_strip_dylibs \
    -Xlinker -exported_symbol -Xlinker _main \
    -Xlinker -no_function_starts \
    -Xlinker -no_data_in_code_info \
    -Xlinker -mllvm -Xlinker -enable-machine-outliner=always \
    -Xlinker -mllvm -Xlinker -machine-outliner-reruns=8 \
    -Xlinker -mllvm -Xlinker -inline-threshold=5 \
    -Xlinker -mllvm -Xlinker -enable-merge-functions \
    -Xlinker -mllvm -Xlinker -mergefunc-use-aliases \
    -Xlinker -mllvm -Xlinker -enable-global-merge \
    -o "$MACAPP_BIN"

if [[ ! -x "$MACAPP_BIN" ]]; then
    echo "FAIL: Release FlxMacApp binary not found at $MACAPP_BIN" >&2
    exit 1
fi

echo ""
echo "=== [3/7] Assemble All-in-One flx.app (FlxMacApp + Helpers/flxctl + 26 Locales), Strip & Codesign ==="
rm -rf "$DIST_DIR"
mkdir -p \
    "$APP_BUNDLE/Contents/MacOS" \
    "$APP_BUNDLE/Contents/Helpers" \
    "$APP_BUNDLE/Contents/PlugIns" \
    "$APP_BUNDLE/Contents/Resources/locales"

cp "$MACAPP_BIN" "$APP_BUNDLE/Contents/MacOS/FlxMacApp"
cp "$FLXCTL_BIN" "$APP_BUNDLE/Contents/Helpers/flxctl"
chmod 755 "$APP_BUNDLE/Contents/MacOS/FlxMacApp" "$APP_BUNDLE/Contents/Helpers/flxctl"
strip -N "$APP_BUNDLE/Contents/MacOS/FlxMacApp"

# Bundle 200-locale manifest and all 26 Tier-1/2 JSON language packs as lossless LZMA archive
PACK_COUNT="$(python3 - "$REPO_ROOT/locales" "$APP_BUNDLE/Contents/Resources/locales/locales.lzma" <<'PY'
import json
import lzma
import sys
from pathlib import Path

src_dir = Path(sys.argv[1])
dst_file = Path(sys.argv[2])
manifest = json.loads((src_dir / "manifest.json").read_text(encoding="utf-8"))
packs = {}
for src in sorted(src_dir.glob("*.json")):
    if src.name == "manifest.json":
        continue
    packs[src.stem] = json.loads(src.read_text(encoding="utf-8"))
all_keys = sorted({k for d in packs.values() for k in d.keys()})
table_packs = {loc: [d.get(k, "") for k in all_keys] for loc, d in packs.items()}
raw = json.dumps({"manifest": manifest, "keys": all_keys, "packs": table_packs}, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
dst_file.write_bytes(lzma.compress(
    raw,
    format=lzma.FORMAT_XZ,
    filters=[{
        "id": lzma.FILTER_LZMA2,
        "preset": 9 | lzma.PRESET_EXTREME,
        "lc": 2, "lp": 0, "pb": 0, "nice_len": 273, "mf": lzma.MF_BT4,
    }],
))
print(len(packs))
PY
)"

# Generate official Eastern Five Spirits "Youkun" macOS squircle AppIcon.icns (< 60 KB) via native Swift/CoreGraphics (0 external deps)
APP_ICON_OUT="$APP_BUNDLE/Contents/Resources/AppIcon.icns"
swift - "$APP_ICON_OUT" <<'SWIFT_ICON'
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let outURL = URL(fileURLWithPath: CommandLine.arguments[1])
let space = CGColorSpace(name: CGColorSpace.sRGB)!

let secondarySvg =
    "M350 123C353 126 357 127 361 132C365 136 371 141 373 150C377 163 380 190 383 209" +
    "C380 212 379 217 374 218C366 220 344 220 335 220C328 220 325 220 319 216" +
    "C313 213 304 205 297 199C309 189 324 179 333 167C342 154 344 137 350 123Z"

let primarySvg =
    "M417 242C406 254 397 269 383 281C368 293 347 306 331 314C315 322 302 325 284 329" +
    "C266 333 246 330 223 338C201 346 167 368 149 376C137 382 126 384 117 386" +
    "C108 388 102 388 94 389C107 384 120 381 133 375C146 368 162 358 173 350" +
    "C183 342 188 336 194 326C200 317 204 305 206 294C209 283 209 274 206 262" +
    "C204 250 198 234 191 222C184 210 175 199 164 189C153 180 138 172 126 165" +
    "C132 163 138 160 146 159C154 158 164 158 175 159C187 160 204 163 216 167" +
    "C228 172 237 176 250 184C266 195 300 222 317 233C330 241 341 245 352 248" +
    "C364 251 376 252 387 251C398 250 407 245 417 242Z " +
    "M315 211C324 212 331 215 342 215C353 215 372 212 382 213C391 214 397 221 403 222" +
    "C407 224 411 224 415 224C408 228 403 233 394 234C385 236 372 236 362 235" +
    "C353 233 346 230 339 226C331 223 322 217 315 212L315 211Z"

func parseSvgPath(_ d: String) -> CGPath {
    let bytes = Array(d.utf8)
    let n = bytes.count
    var i = 0
    func num() -> CGFloat {
        while i < n && bytes[i] == 0x20 { i += 1 }
        var v = 0
        while i < n && bytes[i] >= 0x30 && bytes[i] <= 0x39 { v = v * 10 + Int(bytes[i] - 0x30); i += 1 }
        return CGFloat(v)
    }
    let p = CGMutablePath()
    while i < n {
        let b = bytes[i]
        if b == 0x20 { i += 1; continue }
        i += 1
        if b == 0x4D { p.move(to: CGPoint(x: num(), y: num())) }
        else if b == 0x4C { p.addLine(to: CGPoint(x: num(), y: num())) }
        else if b == 0x43 {
            let c1 = CGPoint(x: num(), y: num())
            let c2 = CGPoint(x: num(), y: num())
            p.addCurve(to: CGPoint(x: num(), y: num()), control1: c1, control2: c2)
        } else if b == 0x5A { p.closeSubpath() }
    }
    return p
}

let secondaryPath = parseSvgPath(secondarySvg)
let primaryPath = parseSvgPath(primarySvg)

func makeIconPNG(size: Int) -> Data {
    let s = CGFloat(size)
    let ctx = CGContext(
        data: nil, width: size, height: size,
        bitsPerComponent: 8, bytesPerRow: size * 4, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)
    ctx.interpolationQuality = .high

    // Render in canonical 512x512 top-down SVG coordinate space (exact app-icon.svg fidelity)
    ctx.saveGState()
    ctx.translateBy(x: 0, y: s)
    ctx.scaleBy(x: s / 512.0, y: -s / 512.0)

    let box = CGRect(x: 16, y: 16, width: 480, height: 480)
    let squircle = CGPath(roundedRect: box, cornerWidth: 108, cornerHeight: 108, transform: nil)

    // Matte obsidian vertical linear gradient (#1C1C1C top -> #0E0E0E bottom)
    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.clip()
    let gradColors = [
        CGColor(colorSpace: space, components: [28.0/255.0, 28.0/255.0, 28.0/255.0, 1.0])!,
        CGColor(colorSpace: space, components: [14.0/255.0, 14.0/255.0, 14.0/255.0, 1.0])!
    ] as CFArray
    let grad = CGGradient(colorsSpace: space, colors: gradColors, locations: [0.0, 1.0])!
    ctx.drawLinearGradient(grad, start: CGPoint(x: 256, y: 16), end: CGPoint(x: 256, y: 496), options: [])
    ctx.restoreGState()

    // Official Youkun dual-facet silhouette inside 64% optical safe zone
    ctx.addPath(secondaryPath)
    ctx.setFillColor(CGColor(colorSpace: space, components: [166.0/255.0, 166.0/255.0, 166.0/255.0, 1.0])!)
    ctx.fillPath(using: .evenOdd)

    ctx.addPath(primaryPath)
    ctx.setFillColor(CGColor(colorSpace: space, components: [247.0/255.0, 247.0/255.0, 247.0/255.0, 1.0])!)
    ctx.fillPath(using: .evenOdd)

    // Subtle crisp 1px (2u @ 512) rim stroke (#FFFFFF @ 0.12)
    ctx.addPath(squircle)
    ctx.setStrokeColor(CGColor(colorSpace: space, components: [1.0, 1.0, 1.0, 0.12])!)
    ctx.setLineWidth(2.0)
    ctx.strokePath()
    ctx.restoreGState()

    let img = ctx.makeImage()!
    let data = NSMutableData()
    let dest = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, img, nil)
    CGImageDestinationFinalize(dest)
    return data as Data
}

// Pack crisp PNG representations into a standard Apple ICNS container (< 60 KB total)
let entries: [(String, Int)] = [
    ("icp5", 32),
    ("ic11", 64),
    ("ic07", 128),
    ("ic08", 256)
]
var body = Data()
for (fourCC, dim) in entries {
    let png = makeIconPNG(size: dim)
    body.append(contentsOf: fourCC.utf8)
    var chunkLen = UInt32(8 + png.count).bigEndian
    withUnsafeBytes(of: &chunkLen) { body.append(contentsOf: $0) }
    body.append(png)
}
var icns = Data("icns".utf8)
var totalLen = UInt32(8 + body.count).bigEndian
withUnsafeBytes(of: &totalLen) { icns.append(contentsOf: $0) }
icns.append(body)
try icns.write(to: outURL)
SWIFT_ICON

python3 - "$APP_ICON_OUT" <<'PY'
import struct, sys, zlib
from pathlib import Path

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

p = Path(sys.argv[1])
data = p.read_bytes()
pos, body = 8, bytearray()
while pos < len(data):
    fourcc = data[pos:pos + 4]
    clen = struct.unpack(">I", data[pos + 4:pos + 8])[0]
    payload = recompress_png(data[pos + 8:pos + clen])
    body += fourcc + struct.pack(">I", 8 + len(payload)) + payload
    pos += clen
p.write_bytes(b"icns" + struct.pack(">I", 8 + len(body)) + bytes(body))
PY

ICON_BYTES="$(stat -f%z "$APP_ICON_OUT")"
ICON_INFO="$(file "$APP_ICON_OUT")"
echo "AppIcon check: $ICON_INFO ($ICON_BYTES bytes)"
if [[ "$ICON_BYTES" -gt 61440 ]]; then
    echo "FAIL: AppIcon.icns ($ICON_BYTES bytes) exceeds 60 KB budget!" >&2
    exit 1
fi

cat > "$APP_BUNDLE/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>flx</string>
    <key>CFBundleExecutable</key>
    <string>FlxMacApp</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>dev.flx.macos</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>flx</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>14.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSAppSleepDisabled</key>
    <true/>
    <key>NSCameraUsageDescription</key>
    <string>flx uses your camera only when you choose Scan QR to import a subscription or node code.</string>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
PLIST

SAFARI_APPEX="$APP_BUNDLE/Contents/PlugIns/FlxSafariExtension.appex"
bash "$REPO_ROOT/clients/browser-extension/safari/build-safari-extension.sh" \
    --out "$SAFARI_APPEX" \
    --minify

EXT_POINT="$(/usr/libexec/PlistBuddy -c 'Print :NSExtension:NSExtensionPointIdentifier' "$SAFARI_APPEX/Contents/Info.plist" 2>/dev/null || echo "")"
EXT_BID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$SAFARI_APPEX/Contents/Info.plist" 2>/dev/null || echo "")"
if [[ "$EXT_POINT" != "com.apple.Safari.web-extension" || "$EXT_BID" != "dev.flx.macos.safari-extension" ]]; then
    echo "FAIL: Embedded Safari extension plist mismatch (point='$EXT_POINT', bundle_id='$EXT_BID')" >&2
    exit 1
fi
APP_BN="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleName' "$APP_BUNDLE/Contents/Info.plist" 2>/dev/null || echo "")"
APP_DN="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleDisplayName' "$APP_BUNDLE/Contents/Info.plist" 2>/dev/null || echo "")"
EXT_BN="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleName' "$SAFARI_APPEX/Contents/Info.plist" 2>/dev/null || echo "")"
EXT_DN="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleDisplayName' "$SAFARI_APPEX/Contents/Info.plist" 2>/dev/null || echo "")"
if [[ "$(basename "$APP_BUNDLE")" != "flx.app" || "$APP_BN" != "flx" || "$APP_DN" != "flx" || "$EXT_BN" != "flx" || "$EXT_DN" != "flx" ]]; then
    echo "FAIL: Lowercase brand invariant violated (bundle='$(basename "$APP_BUNDLE")', app='$APP_BN'/'$APP_DN', ext='$EXT_BN'/'$EXT_DN')" >&2
    exit 1
fi
echo "Safari PlugIn check: $SAFARI_APPEX (point=$EXT_POINT, id=$EXT_BID, brand=flx)"

for bin in "$APP_BUNDLE/Contents/MacOS/FlxMacApp" "$APP_BUNDLE/Contents/Helpers/flxctl" "$SAFARI_APPEX/Contents/MacOS/FlxSafariExtension"; do
    FILE_INFO="$(file "$bin")"
    echo "Mach-O check: $FILE_INFO"
    if [[ "$FILE_INFO" != *"Mach-O"* ]]; then
        echo "FAIL: $bin is not a native Mach-O executable!" >&2
        exit 1
    fi
done

if ! otool -l "$APP_BUNDLE/Contents/MacOS/FlxMacApp" | grep -F "sectname __swift5_fieldmd" >/dev/null; then
    echo "FAIL: FlxMacApp is missing __swift5_fieldmd reflection metadata (breaks SwiftUI/Combine ObservableObject)!" >&2
    exit 1
fi
echo "Reflection metadata check: __swift5_fieldmd present in FlxMacApp Mach-O"

codesign --force --sign - "$SAFARI_APPEX"
codesign --force --deep --sign - "$APP_BUNDLE"
echo "--- codesign -dvv ---"
codesign -dvv "$APP_BUNDLE" 2>&1
echo "--- codesign --verify --deep --strict ---"
codesign --verify --strict --verbose=2 "$SAFARI_APPEX" 2>&1
codesign --verify --deep --strict --verbose=2 "$APP_BUNDLE" 2>&1

MACAPP_BYTES="$(stat -f%z "$APP_BUNDLE/Contents/MacOS/FlxMacApp")"
FLXCTL_BYTES="$(stat -f%z "$APP_BUNDLE/Contents/Helpers/flxctl")"
SAFARI_BYTES="$(python3 - "$SAFARI_APPEX" <<'PY'
import sys
from pathlib import Path
root = Path(sys.argv[1])
print(sum(p.stat().st_size for p in root.rglob("*") if p.is_file() and not p.is_symlink()))
PY
)"
BUNDLE_BYTES="$(python3 - "$APP_BUNDLE" <<'PY'
import sys
from pathlib import Path
root = Path(sys.argv[1])
total = sum(p.stat().st_size for p in root.rglob("*") if p.is_file() and not p.is_symlink())
print(total)
PY
)"
# PACK_COUNT already computed when assembling locales.lzma (26 Tier-1/2 packs + 200-locale manifest)

python3 - "$MACAPP_BYTES" "$FLXCTL_BYTES" "$SAFARI_BYTES" "$BUNDLE_BYTES" "$MAX_SINGLE_BINARY_BYTES" "$MAX_APP_BUNDLE_BYTES" "$PACK_COUNT" <<'PY'
import sys
mac_b, ctl_b, saf_b, app_b, max_single, max_app, packs = map(int, sys.argv[1:])
mb = 1024 * 1024
print(f"FlxMacApp Mach-O size : {mac_b:,} bytes ({mac_b / mb:.3f} MB) — limit: {max_single / mb:.3f} MB")
print(f"flxctl Mach-O size    : {ctl_b:,} bytes ({ctl_b / mb:.3f} MB) — limit: {max_single / mb:.3f} MB")
print(f"Safari .appex size    : {saf_b:,} bytes ({saf_b / 1024:.1f} KB)")
print(f"All-in-one flx.app    : {app_b:,} bytes ({app_b / mb:.3f} MB) — limit: {max_app / mb:.3f} MB")
print(f"Bundled locale packs  : {packs} (+ manifest.json)")
if mac_b > max_single:
    print(f"FAIL: FlxMacApp ({mac_b} bytes) exceeds {max_single / mb:.2f} MB limit!", file=sys.stderr)
    sys.exit(1)
if ctl_b > max_single:
    print(f"FAIL: flxctl ({ctl_b} bytes) exceeds {max_single / mb:.2f} MB limit!", file=sys.stderr)
    sys.exit(1)
if app_b > max_app:
    print(f"FAIL: All-in-one flx.app ({app_b} bytes) exceeds {max_app / mb:.2f} MB limit!", file=sys.stderr)
    sys.exit(1)
print(f"PASS size redline: flx.app is {app_b / mb:.3f} MB (<= {max_app / mb:.3f} MB)")
PY

echo ""
echo "=== [4/7] Real Signed flx.app GUI Cold-Start & Resident Memory Benchmark (--bench-startup-json) ==="
python3 - "$APP_BUNDLE/Contents/MacOS/FlxMacApp" "$APP_BUNDLE/Contents/Resources/locales" <<'PY'
import json
import os
import statistics
import subprocess
import sys
import time

bin_path = sys.argv[1]
locales_dir = sys.argv[2]
env = os.environ.copy()
env["FLX_LOCALES_DIR"] = locales_dir

def run_once():
    t0 = time.perf_counter()
    proc = subprocess.run(
        [bin_path, "--bench-startup-json"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=10,
        check=False,
    )
    wall_ms = (time.perf_counter() - t0) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(
            f"FlxMacApp --bench-startup-json exited with {proc.returncode}: {proc.stderr.strip()}"
        )
    lines = [ln.strip() for ln in proc.stdout.splitlines() if ln.strip()]
    if not lines:
        raise RuntimeError("FlxMacApp --bench-startup-json produced empty stdout")
    payload = json.loads(lines[-1])
    if not payload.get("ok"):
        raise RuntimeError(f"FlxMacApp startup benchmark reported ok=false: {payload}")
    if not payload.get("inspector_deferred"):
        raise RuntimeError(f"Expected inspector_deferred=true on cold start: {payload}")
    if not payload.get("menu_bar_ready"):
        raise RuntimeError(f"Expected menu_bar_ready=true: {payload}")
    if not payload.get("observable_reactive"):
        raise RuntimeError(f"Expected observable_reactive=true (Combine/SwiftUI reflection intact): {payload}")
    if payload.get("rss_kb", 0) <= 0 or payload.get("startup_ms", 0) <= 0:
        raise RuntimeError(f"Invalid non-positive startup/RSS metrics: {payload}")
    return wall_ms, payload

# 1 warmup run (macOS AMFI/dyld first-launch signature verification) + 5 measured runs
_ = run_once()
wall_samples = []
init_samples = []
rss_kb_samples = []
footprint_kb_samples = []
last_payload = None
for _ in range(5):
    w_ms, data = run_once()
    wall_samples.append(w_ms)
    init_samples.append(float(data["startup_ms"]))
    rss_kb_samples.append(int(data["rss_kb"]))
    footprint_kb_samples.append(int(data.get("phys_footprint_kb", data["rss_kb"])))
    last_payload = data

med_wall = statistics.median(wall_samples)
med_init = statistics.median(init_samples)
med_rss_kb = int(statistics.median(rss_kb_samples))
med_rss_mb = med_rss_kb / 1024.0
med_fp_kb = int(statistics.median(footprint_kb_samples))
med_fp_mb = med_fp_kb / 1024.0

print(f"FlxMacApp GUI cold start (5 runs): internal_init median={med_init:.2f} ms, process_wall median={med_wall:.2f} ms (limit < 500.00 ms)")
print(f"FlxMacApp GUI idle memory (5 runs): resident RSS={med_rss_mb:.2f} MB ({med_rss_kb:,} KB), phys_footprint={med_fp_mb:.2f} MB ({med_fp_kb:,} KB)")
print(f"FlxMacApp GUI deferred state      : inspector_deferred={last_payload['inspector_deferred']}, menu_bar_ready={last_payload['menu_bar_ready']}, locales={last_payload['locales_loaded']}, theme={last_payload['theme']}")
if "phases_ms" in last_payload:
    print(f"FlxMacApp GUI phase profile (last): {json.dumps(last_payload['phases_ms'], sort_keys=True)}")

if med_wall >= 500.0:
    print(f"FAIL: FlxMacApp process wall cold-start median {med_wall:.2f} ms >= 500.00 ms", file=sys.stderr)
    sys.exit(1)
if med_rss_mb >= 100.0:
    print(f"FAIL: FlxMacApp resident RSS {med_rss_mb:.2f} MB >= 100.00 MB", file=sys.stderr)
    sys.exit(1)

# Verify zero residual FlxMacApp processes from this bundle
pgrep = subprocess.run(["pgrep", "-f", bin_path], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
if pgrep.returncode == 0 and pgrep.stdout.strip():
    print(f"FAIL: Residual FlxMacApp process(es) left behind: {pgrep.stdout.strip()}", file=sys.stderr)
    sys.exit(1)
print("PASS GUI cold-start, RSS & zero-residual-process redlines.")
PY

echo ""
echo "=== [5/7] Swift XCTest + Real Swift <-> Rust Wave 8B/9 Cross-Process UDS E2E ==="
(
    cd "$MACOS_DIR"
    FLX_LIVE_DAEMON_BIN="$APP_BUNDLE/Contents/Helpers/flxctl" swift test -j 2
)

echo ""
if [[ "$RENDER_EVIDENCE" -eq 1 ]]; then
    echo "=== [6/7] Render & Compress 9 Native 2x Retina Screenshots ==="
    mkdir -p "$EVIDENCE_DIR"
    (
        cd "$MACOS_DIR"
        swift build -j 2 -c debug -Xswiftc -DFLX_INCLUDE_EVIDENCE --product FlxMacApp
    )
    EVIDENCE_BIN="$(cd "$MACOS_DIR" && swift build -j 2 -c debug -Xswiftc -DFLX_INCLUDE_EVIDENCE --show-bin-path)/FlxMacApp"
    FLX_LOCALES_DIR="$APP_BUNDLE/Contents/Resources/locales" \
        "$EVIDENCE_BIN" --render-evidence "$EVIDENCE_DIR"

    python3 - "$EVIDENCE_DIR" "$MAX_EVIDENCE_TOTAL_BYTES" <<'PY'
import struct
import sys
import zlib
from pathlib import Path

evidence_dir = Path(sys.argv[1])
max_total = int(sys.argv[2])
expected = [
    "00-macos-light-home.png",
    "01-macos-light-connect.png",
    "02-macos-dark-connect.png",
    "03-macos-ai-governance.png",
    "04-macos-devices-pair.png",
    "05-macos-settings.png",
    "06-macos-menubar-popover.png",
    "07-macos-rules.png",
    "08-macos-logs.png",
]

def optimize_png_zlib(path: Path) -> None:
    """Losslessly re-compress PNG IDAT chunks with zlib level 9."""
    raw = path.read_bytes()
    if raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"{path} is not a valid PNG")
    pos = 8
    chunks = []
    idat_parts = []
    while pos < len(raw):
        length = struct.unpack(">I", raw[pos:pos + 4])[0]
        ctype = raw[pos + 4:pos + 8]
        cdata = raw[pos + 8:pos + 8 + length]
        pos += 12 + length
        if ctype == b"IDAT":
            idat_parts.append(cdata)
        elif ctype == b"IEND":
            compressed = zlib.compress(zlib.decompress(b"".join(idat_parts)), level=9)
            chunks.append((b"IDAT", compressed))
            chunks.append((b"IEND", b""))
        else:
            chunks.append((ctype, cdata))

    out = bytearray(b"\x89PNG\r\n\x1a\n")
    for ctype, cdata in chunks:
        out += struct.pack(">I", len(cdata))
        out += ctype + cdata
        out += struct.pack(">I", zlib.crc32(ctype + cdata) & 0xFFFFFFFF)
    if len(out) < len(raw):
        path.write_bytes(bytes(out))

total = 0
for name in expected:
    p = evidence_dir / name
    if not p.is_file():
        print(f"FAIL: Missing screenshot {p}", file=sys.stderr)
        sys.exit(1)
    optimize_png_zlib(p)
    data = p.read_bytes()
    w, h = struct.unpack(">II", data[16:24])
    size = len(data)
    total += size
    print(f"  {name}: {w}x{h} px, {size:,} bytes ({size / 1024:.1f} KB)")

print(f"Total {len(expected)}x 2x-Retina screenshots: {total:,} bytes ({total / 1024:.1f} KB) — limit: {max_total // 1024} KB")
if total >= max_total:
    print(f"FAIL: Total evidence size {total} bytes exceeds {max_total} byte limit!", file=sys.stderr)
    sys.exit(1)

wave31_dir = evidence_dir / "wave31"
expected_w31 = [
    "w31-01-light-multi-circle.png",
    "w31-02-dark-multi-circle.png",
    "w31-03-light-outbound-group-sheet.png",
    "w31-04-dark-outbound-group-sheet.png",
    "w31-05-light-single-circle-hidden.png",
    "w31-06-dark-single-circle-hidden.png",
    "w31-07-dark-home-expanded.png",
    "w31-08-light-outbound-group-create.png",
]
w31_total = 0
for name in expected_w31:
    p = wave31_dir / name
    if not p.is_file():
        print(f"FAIL: Missing Wave 31 screenshot {p}", file=sys.stderr)
        sys.exit(1)
    optimize_png_zlib(p)
    data = p.read_bytes()
    w, h = struct.unpack(">II", data[16:24])
    size = len(data)
    w31_total += size
    print(f"  wave31/{name}: {w}x{h} px, {size:,} bytes ({size / 1024:.1f} KB)")
print(f"Total {len(expected_w31)}x Wave 31 2x-Retina screenshots: {w31_total:,} bytes ({w31_total / 1024:.1f} KB)")
PY
else
    echo "=== [6/7] Skipping screenshot re-render (pass --render-evidence to regenerate) ==="
fi

echo ""
echo "=== [7/7] Static Quality Gates (0 Emoji, 0 Infinite Animations, ALL .swift <= 400 Lines, 0 Leak) ==="
python3 - "$MACOS_DIR" "$MAX_SOURCE_LINES" <<'PY'
import re
import sys
from pathlib import Path

macos_dir = Path(sys.argv[1])
max_lines = int(sys.argv[2])

emoji_hits = []
infinite_hits = []
line_hits = []
leak_hits = []

INFINITE_RE = re.compile(r"\.repeatForever\b|repeatForever\s*\(")
LEAK_RE = re.compile(r"/Users/[A-Za-z0-9._-]+/|sk-[A-Za-z0-9]{20,}|ghp_[A-Za-z0-9]{20,}")

all_files = sorted(
    p for p in macos_dir.rglob("*.swift")
    if ".build" not in p.parts and "dist" not in p.parts
)
max_seen = 0
max_seen_file = ""

for path in all_files:
    lines = path.read_text(encoding="utf-8").splitlines()
    if len(lines) > max_seen:
        max_seen = len(lines)
        max_seen_file = str(path.relative_to(macos_dir))
    if len(lines) > max_lines:
        line_hits.append((str(path.relative_to(macos_dir)), len(lines)))
    for lineno, line in enumerate(lines, start=1):
        if INFINITE_RE.search(line):
            infinite_hits.append((str(path), lineno, line.strip()))
        if LEAK_RE.search(line):
            leak_hits.append((str(path), lineno, line.strip()))
        for ch in line:
            cp = ord(ch)
            if (
                0x1F300 <= cp <= 0x1FAFF
                or 0x2600 <= cp <= 0x27BF
                or 0x1F1E6 <= cp <= 0x1F1FF
                or cp == 0xFE0F
            ):
                emoji_hits.append((str(path), lineno, f"U+{cp:04X}"))

errors = False
for label, hits in [
    ("forbidden emoji codepoint(s)", emoji_hits),
    ("forbidden infinite animation(s)", infinite_hits),
    (f"Swift file(s) exceeding {max_lines} lines", line_hits),
    ("personal path or secret leak(s)", leak_hits),
]:
    if hits:
        print(f"FAIL: Found {len(hits)} {label}:", file=sys.stderr)
        for hit in hits[:20]:
            print(f"  - {hit}", file=sys.stderr)
        errors = True

if errors:
    sys.exit(1)

print(
    f"PASS static scan ({len(all_files)} Swift files incl. Sources/ & Tests/: "
    f"0 emoji, 0 infinite animations, all <= {max_lines} lines [max={max_seen} in {max_seen_file}], 0 personal path/secret leaks)"
)
PY

python3 -O "$SCRIPT_DIR/check-sovereign-permissions.py" --selftest --check --macos-dir "$MACOS_DIR"

echo ""
echo "ALL WAVE 10D FLAGSHIP CRAFT MACOS VERIFICATION GATES PASSED."
