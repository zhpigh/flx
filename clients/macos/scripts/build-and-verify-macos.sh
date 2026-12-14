#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Wave 8B All-in-One (<= 6 MB) Native macOS Flx.app — Build, Bundle, Codesign,
# Real Swift <-> Rust Cross-Process UDS E2E, 2x Retina Evidence & Static Gate Script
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

MAX_SINGLE_BINARY_BYTES=$((5 * 1024 * 1024))
MAX_APP_BUNDLE_BYTES=$((6 * 1024 * 1024))
MAX_EVIDENCE_TOTAL_BYTES=$((900 * 1024))
MAX_SOURCE_LINES=400

cleanup() {
    if [[ "$KEEP_ARTIFACTS" -ne 1 ]]; then
        rm -rf "$DIST_DIR" "$MACOS_DIR/.build"
    fi
}
trap cleanup EXIT

echo "=== [1/6] Build Real Rust flxctl release-cli Binary (CARGO_BUILD_JOBS=2) ==="
(
    cd "$REPO_ROOT"
    CARGO_BUILD_JOBS=2 cargo build --profile release-cli -p flx-cli --bin flxctl
)
FLXCTL_BIN="$REPO_ROOT/target/release-cli/flxctl"
if [[ ! -x "$FLXCTL_BIN" ]]; then
    echo "FAIL: release-cli flxctl binary not found at $FLXCTL_BIN" >&2
    exit 1
fi

echo ""
echo "=== [2/6] Build Native SwiftUI FlxMacApp Release Binary (swift build -j 2 -c release) ==="
swift --version
(
    cd "$MACOS_DIR"
    swift build -j 2 -c release
)
BIN_DIR="$(cd "$MACOS_DIR" && swift build -j 2 -c release --show-bin-path)"
MACAPP_BIN="$BIN_DIR/FlxMacApp"
if [[ ! -x "$MACAPP_BIN" ]]; then
    echo "FAIL: Release FlxMacApp binary not found at $MACAPP_BIN" >&2
    exit 1
fi

echo ""
echo "=== [3/6] Assemble All-in-One Flx.app (FlxMacApp + Helpers/flxctl + 26 Locales) & Codesign ==="
rm -rf "$DIST_DIR"
mkdir -p \
    "$APP_BUNDLE/Contents/MacOS" \
    "$APP_BUNDLE/Contents/Helpers" \
    "$APP_BUNDLE/Contents/Resources/locales"

cp "$MACAPP_BIN" "$APP_BUNDLE/Contents/MacOS/FlxMacApp"
cp "$FLXCTL_BIN" "$APP_BUNDLE/Contents/Helpers/flxctl"
chmod 755 "$APP_BUNDLE/Contents/MacOS/FlxMacApp" "$APP_BUNDLE/Contents/Helpers/flxctl"
strip -x "$APP_BUNDLE/Contents/MacOS/FlxMacApp" 2>/dev/null || true

# Bundle 200-locale manifest and all 26 Tier-1/2 JSON language packs
cp "$REPO_ROOT/locales/manifest.json" "$APP_BUNDLE/Contents/Resources/locales/"
cp "$REPO_ROOT/locales/"*.json "$APP_BUNDLE/Contents/Resources/locales/"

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
PACK_COUNT="$(find "$APP_BUNDLE/Contents/Resources/locales" -maxdepth 1 -name '*.json' ! -name 'manifest.json' | wc -l | tr -d ' ')"

python3 - "$MACAPP_BYTES" "$FLXCTL_BYTES" "$BUNDLE_BYTES" "$MAX_SINGLE_BINARY_BYTES" "$MAX_APP_BUNDLE_BYTES" "$PACK_COUNT" <<'PY'
import sys
mac_b, ctl_b, app_b, max_single, max_app, packs = map(int, sys.argv[1:])
mb = 1024 * 1024
print(f"FlxMacApp Mach-O size : {mac_b:,} bytes ({mac_b / mb:.3f} MB) — limit: 5.000 MB")
print(f"flxctl Mach-O size    : {ctl_b:,} bytes ({ctl_b / mb:.3f} MB) — limit: 5.000 MB")
print(f"All-in-one Flx.app    : {app_b:,} bytes ({app_b / mb:.3f} MB) — limit: 6.000 MB")
print(f"Bundled locale packs  : {packs} (+ manifest.json)")
if mac_b >= max_single:
    print(f"FAIL: FlxMacApp ({mac_b} bytes) exceeds 5 MB limit!", file=sys.stderr)
    sys.exit(1)
if ctl_b >= max_single:
    print(f"FAIL: flxctl ({ctl_b} bytes) exceeds 5 MB limit!", file=sys.stderr)
    sys.exit(1)
if app_b >= max_app:
    print(f"FAIL: All-in-one Flx.app ({app_b} bytes) exceeds 6 MB limit!", file=sys.stderr)
    sys.exit(1)
print(f"PASS size redline: Flx.app is {app_b / mb:.3f} MB (< 6.000 MB, {201.0 / (app_b / mb):.1f}x smaller than Clash Verge 201 MB)")
PY

echo ""
echo "=== [4/6] Swift XCTest + Real Swift <-> Rust Wave 8B Cross-Process UDS E2E ==="
(
    cd "$MACOS_DIR"
    FLX_LIVE_DAEMON_BIN="$APP_BUNDLE/Contents/Helpers/flxctl" swift test -j 2
)

echo ""
if [[ "$RENDER_EVIDENCE" -eq 1 ]]; then
    echo "=== [5/6] Render & Compress 6 Native 2x Retina Screenshots ==="
    mkdir -p "$EVIDENCE_DIR"
    FLX_LOCALES_DIR="$APP_BUNDLE/Contents/Resources/locales" \
        "$APP_BUNDLE/Contents/MacOS/FlxMacApp" --render-evidence "$EVIDENCE_DIR"

    python3 - "$EVIDENCE_DIR" "$MAX_EVIDENCE_TOTAL_BYTES" <<'PY'
import struct
import sys
import zlib
from pathlib import Path

evidence_dir = Path(sys.argv[1])
max_total = int(sys.argv[2])
expected = [
    "01-macos-light-main.png",
    "02-macos-dark-mesh-heal.png",
    "03-macos-midnight-import-warning.png",
    "04-macos-warm-paper-ai-lease.png",
    "05-macos-high-contrast-ar-rtl.png",
    "06-macos-menubar-popover.png",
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

print(f"Total 6x 2x-Retina screenshots: {total:,} bytes ({total / 1024:.1f} KB) — limit: {max_total // 1024} KB")
if total >= max_total:
    print(f"FAIL: Total evidence size {total} bytes exceeds {max_total} byte limit!", file=sys.stderr)
    sys.exit(1)
PY
else
    echo "=== [5/6] Skipping screenshot re-render (pass --render-evidence to regenerate) ==="
fi

echo ""
echo "=== [6/6] Static Quality Gates (0 Emoji, 0 Infinite Animations, <= 400 Lines, 0 Leak) ==="
python3 - "$MACOS_DIR/Sources" "$MACOS_DIR/Tests" "$MAX_SOURCE_LINES" <<'PY'
import re
import sys
from pathlib import Path

sources_dir = Path(sys.argv[1])
tests_dir = Path(sys.argv[2])
max_lines = int(sys.argv[3])

emoji_hits = []
infinite_hits = []
line_hits = []
leak_hits = []

INFINITE_RE = re.compile(r"\.repeatForever\b|repeatForever\s*\(")
LEAK_RE = re.compile(r"/Users/[A-Za-z0-9._-]+/|sk-[A-Za-z0-9]{20,}|ghp_[A-Za-z0-9]{20,}")

source_files = sorted(sources_dir.rglob("*.swift"))
all_files = source_files + sorted(tests_dir.rglob("*.swift"))

for path in source_files:
    lines = path.read_text(encoding="utf-8").splitlines()
    if len(lines) > max_lines:
        line_hits.append((str(path), len(lines)))

for path in all_files:
    lines = path.read_text(encoding="utf-8").splitlines()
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
    (f"Swift source file(s) exceeding {max_lines} lines", line_hits),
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
    f"PASS static scan ({len(source_files)} source files + {len(all_files) - len(source_files)} test files: "
    f"0 emoji, 0 infinite animations, all sources <= {max_lines} lines, 0 personal path/secret leaks)"
)
PY

echo ""
echo "ALL WAVE 8B MACOS ALL-IN-ONE VERIFICATION GATES PASSED."
