#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Wave 9 All-in-One (<= 5 MB) Native macOS Flx.app — Lean Build, Strip, Codesign,
# Real GUI Startup/RSS Benchmark, Swift <-> Rust Cross-Process UDS E2E & Static Gate Script
#
# Usage:
#   bash clients/macos/scripts/build-and-verify-macos.sh [--keep-artifacts] [--render-evidence]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MACOS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$MACOS_DIR/../.." && pwd)"
DIST_DIR="$MACOS_DIR/dist"
APP_BUNDLE="$DIST_DIR/Flx.app"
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
MAX_APP_BUNDLE_BYTES=$((5 * 1024 * 1024))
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
    -cross-module-optimization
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
    -Xcc -fmodule-map-file="$LTO_STAGE/module.modulemap"
    -Xcc -I -Xcc "$MACOS_DIR/Sources/FlxCopyBlob/include"
)

swiftc "${SWIFT_LTO_FLAGS[@]}" \
    -module-name FlxClientCore \
    -emit-module -emit-module-path "$LTO_STAGE/FlxClientCore.swiftmodule" \
    -c "$MACOS_DIR"/Sources/FlxClientCore/*.swift \
    -o "$LTO_STAGE/FlxClientCore.o"

swiftc "${SWIFT_LTO_FLAGS[@]}" \
    -Xfrontend -disable-concrete-type-metadata-mangled-name-accessors \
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
    -Xlinker -mllvm -Xlinker -machine-outliner-reruns=5 \
    -Xlinker -mllvm -Xlinker -inline-threshold=5 \
    -Xlinker -mllvm -Xlinker -enable-merge-functions \
    -Xlinker -mllvm -Xlinker -mergefunc-use-aliases \
    -o "$MACAPP_BIN"

if [[ ! -x "$MACAPP_BIN" ]]; then
    echo "FAIL: Release FlxMacApp binary not found at $MACAPP_BIN" >&2
    exit 1
fi

echo ""
echo "=== [3/7] Assemble All-in-One Flx.app (FlxMacApp + Helpers/flxctl + 26 Locales), Strip & Codesign ==="
rm -rf "$DIST_DIR"
mkdir -p \
    "$APP_BUNDLE/Contents/MacOS" \
    "$APP_BUNDLE/Contents/Helpers" \
    "$APP_BUNDLE/Contents/Resources/locales"

cp "$MACAPP_BIN" "$APP_BUNDLE/Contents/MacOS/FlxMacApp"
cp "$FLXCTL_BIN" "$APP_BUNDLE/Contents/Helpers/flxctl"
chmod 755 "$APP_BUNDLE/Contents/MacOS/FlxMacApp" "$APP_BUNDLE/Contents/Helpers/flxctl"
strip "$APP_BUNDLE/Contents/MacOS/FlxMacApp"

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
dst_file.write_bytes(lzma.compress(raw, preset=9 | lzma.PRESET_EXTREME))
print(len(packs))
PY
)"

# Generate bespoke macOS squircle AppIcon.icns (< 60 KB) via native Swift/CoreGraphics (0 external deps)
APP_ICON_OUT="$APP_BUNDLE/Contents/Resources/AppIcon.icns"
swift - "$APP_ICON_OUT" <<'SWIFT_ICON'
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let outURL = URL(fileURLWithPath: CommandLine.arguments[1])
let space = CGColorSpace(name: CGColorSpace.sRGB)!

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

    // macOS HIG squircle inset & corner radius
    let inset = s * 0.085
    let box = CGRect(x: inset, y: inset, width: s - inset * 2, height: s - inset * 2)
    let corner = box.width * 0.225
    let squircle = CGPath(roundedRect: box, cornerWidth: corner, cornerHeight: corner, transform: nil)

    // Pure neutral charcoal squircle backdrop (lux-ui-design RSI #18: R=G=B, non-black)
    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.setFillColor(CGColor(colorSpace: space, components: [24.0/255.0, 24.0/255.0, 24.0/255.0, 1.0])!)
    ctx.fillPath()
    ctx.addPath(squircle)
    ctx.clip()

    // Centered pure crisp white minimalist dual-arc geometric flow line mark
    let pad = box.width * 0.22
    let g = box.insetBy(dx: pad, dy: pad)
    let flow = CGMutablePath()
    flow.move(to: CGPoint(x: g.minX + g.width * 0.06, y: g.minY + g.height * 0.42))
    flow.addCurve(
        to: CGPoint(x: g.minX + g.width * 0.94, y: g.minY + g.height * 0.66),
        control1: CGPoint(x: g.minX + g.width * 0.34, y: g.minY + g.height * 0.92),
        control2: CGPoint(x: g.minX + g.width * 0.64, y: g.minY + g.height * 0.30)
    )
    flow.move(to: CGPoint(x: g.minX + g.width * 0.14, y: g.minY + g.height * 0.22))
    flow.addCurve(
        to: CGPoint(x: g.minX + g.width * 0.90, y: g.minY + g.height * 0.40),
        control1: CGPoint(x: g.minX + g.width * 0.42, y: g.minY + g.height * 0.62),
        control2: CGPoint(x: g.minX + g.width * 0.66, y: g.minY + g.height * 0.08)
    )

    let strokeW = max(2.0, box.width * 0.095)
    let stroked = flow.copy(strokingWithWidth: strokeW, lineCap: .round, lineJoin: .round, miterLimit: 2)
    ctx.addPath(stroked)
    ctx.setFillColor(CGColor(colorSpace: space, components: [248.0/255.0, 250.0/255.0, 252.0/255.0, 1.0])!)
    ctx.fillPath()

    // Subtle crisp hairline rim around squircle
    let rimPath = CGPath(roundedRect: box.insetBy(dx: max(0.75, s * 0.004), dy: max(0.75, s * 0.004)),
                         cornerWidth: corner, cornerHeight: corner, transform: nil)
    ctx.addPath(rimPath)
    ctx.setStrokeColor(CGColor(colorSpace: space, components: [1.0, 1.0, 1.0, 0.14])!)
    ctx.setLineWidth(max(1.0, s * 0.006))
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
    pos, chunks, idat = 8, [], []
    while pos < len(raw):
        length = struct.unpack(">I", raw[pos:pos + 4])[0]
        ctype, cdata = raw[pos + 4:pos + 8], raw[pos + 8:pos + 8 + length]
        pos += 12 + length
        if ctype == b"IDAT":
            idat.append(cdata)
        elif ctype == b"IEND":
            chunks.append((b"IDAT", zlib.compress(zlib.decompress(b"".join(idat)), level=9)))
            chunks.append((b"IEND", b""))
        elif ctype == b"IHDR":
            chunks.append((ctype, cdata))
    out = bytearray(b"\x89PNG\r\n\x1a\n")
    for ctype, cdata in chunks:
        out += struct.pack(">I", len(cdata)) + ctype + cdata + struct.pack(">I", zlib.crc32(ctype + cdata) & 0xFFFFFFFF)
    return bytes(out) if len(out) < len(raw) else raw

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
    <key>NSCameraUsageDescription</key>
    <string>flx uses your camera only when you choose Scan QR to import a subscription or node code.</string>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
PLIST

for bin in "$APP_BUNDLE/Contents/MacOS/FlxMacApp" "$APP_BUNDLE/Contents/Helpers/flxctl"; do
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

codesign --force --deep --sign - "$APP_BUNDLE"
echo "--- codesign -dvv ---"
codesign -dvv "$APP_BUNDLE" 2>&1
echo "--- codesign --verify --deep --strict ---"
codesign --verify --deep --strict --verbose=2 "$APP_BUNDLE" 2>&1

MACAPP_BYTES="$(stat -f%z "$APP_BUNDLE/Contents/MacOS/FlxMacApp")"
FLXCTL_BYTES="$(stat -f%z "$APP_BUNDLE/Contents/Helpers/flxctl")"
BUNDLE_BYTES="$(python3 - "$APP_BUNDLE" <<'PY'
import sys
from pathlib import Path
root = Path(sys.argv[1])
total = sum(p.stat().st_size for p in root.rglob("*") if p.is_file() and not p.is_symlink())
print(total)
PY
)"
# PACK_COUNT already computed when assembling locales.lzma (26 Tier-1/2 packs + 200-locale manifest)

python3 - "$MACAPP_BYTES" "$FLXCTL_BYTES" "$BUNDLE_BYTES" "$MAX_SINGLE_BINARY_BYTES" "$MAX_APP_BUNDLE_BYTES" "$PACK_COUNT" <<'PY'
import sys
mac_b, ctl_b, app_b, max_single, max_app, packs = map(int, sys.argv[1:])
mb = 1024 * 1024
print(f"FlxMacApp Mach-O size : {mac_b:,} bytes ({mac_b / mb:.3f} MB) — limit: {max_single / mb:.3f} MB")
print(f"flxctl Mach-O size    : {ctl_b:,} bytes ({ctl_b / mb:.3f} MB) — limit: {max_single / mb:.3f} MB")
print(f"All-in-one Flx.app    : {app_b:,} bytes ({app_b / mb:.3f} MB) — limit: {max_app / mb:.3f} MB")
print(f"Bundled locale packs  : {packs} (+ manifest.json)")
if mac_b > max_single:
    print(f"FAIL: FlxMacApp ({mac_b} bytes) exceeds {max_single / mb:.2f} MB limit!", file=sys.stderr)
    sys.exit(1)
if ctl_b > max_single:
    print(f"FAIL: flxctl ({ctl_b} bytes) exceeds {max_single / mb:.2f} MB limit!", file=sys.stderr)
    sys.exit(1)
if app_b > max_app:
    print(f"FAIL: All-in-one Flx.app ({app_b} bytes) exceeds {max_app / mb:.2f} MB limit!", file=sys.stderr)
    sys.exit(1)
print(f"PASS size redline: Flx.app is {app_b / mb:.3f} MB (<= {max_app / mb:.3f} MB, {201.0 / (app_b / mb):.1f}x smaller than Clash Verge 201 MB)")
PY

echo ""
echo "=== [4/7] Real Signed Flx.app GUI Cold-Start & Resident Memory Benchmark (--bench-startup-json) ==="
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

echo ""
echo "ALL WAVE 10D FLAGSHIP CRAFT MACOS VERIFICATION GATES PASSED."
