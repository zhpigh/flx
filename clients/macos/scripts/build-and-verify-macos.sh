#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Wave 3 macOS Native SwiftUI Client — Build, Bundle, Codesign & Verification Script
# Usage:
#   bash clients/macos/scripts/build-and-verify-macos.sh [--keep-artifacts]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MACOS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$MACOS_DIR/../.." && pwd)"
DIST_DIR="$MACOS_DIR/dist"
APP_BUNDLE="$DIST_DIR/Flx.app"
KEEP_ARTIFACTS="${1:-}"
MAX_BINARY_BYTES=$((5 * 1024 * 1024))
MAX_SOURCE_LINES=400

cleanup() {
    if [[ "$KEEP_ARTIFACTS" != "--keep-artifacts" ]]; then
        rm -rf "$DIST_DIR" "$MACOS_DIR/.build"
    fi
}
trap cleanup EXIT

echo "=== [1/5] Swift Toolchain & Unit/UDS E2E Tests ==="
swift --version
(
    cd "$MACOS_DIR"
    swift test -j 2
)

echo ""
echo "=== [2/5] Release Build (swift build -j 2 -c release) ==="
(
    cd "$MACOS_DIR"
    swift build -j 2 -c release
)

BIN_DIR="$(cd "$MACOS_DIR" && swift build -j 2 -c release --show-bin-path)"
BINARY_PATH="$BIN_DIR/FlxMacApp"
if [[ ! -f "$BINARY_PATH" ]]; then
    echo "FAIL: Release binary not found at $BINARY_PATH" >&2
    exit 1
fi

echo ""
echo "=== [3/5] Assemble Standard Flx.app Bundle & Ad-Hoc Codesign ==="
rm -rf "$DIST_DIR"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources/locales"
cp "$BINARY_PATH" "$APP_BUNDLE/Contents/MacOS/FlxMacApp"
chmod 755 "$APP_BUNDLE/Contents/MacOS/FlxMacApp"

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

# Verify native Mach-O executable (never a shell wrapper script)
FILE_INFO="$(file "$APP_BUNDLE/Contents/MacOS/FlxMacApp")"
echo "Executable format: $FILE_INFO"
if [[ "$FILE_INFO" != *"Mach-O"* ]]; then
    echo "FAIL: FlxMacApp is not a native Mach-O executable!" >&2
    exit 1
fi

codesign --force --deep --sign - "$APP_BUNDLE"
echo "--- codesign -dvv ---"
codesign -dvv "$APP_BUNDLE" 2>&1
echo "--- codesign --verify --deep --strict ---"
codesign --verify --deep --strict --verbose=2 "$APP_BUNDLE" 2>&1

echo ""
echo "=== [4/5] Native Mach-O Binary Size Redline (< 5 MB) ==="
BINARY_BYTES="$(stat -f%z "$APP_BUNDLE/Contents/MacOS/FlxMacApp")"
BINARY_MB="$(python3 -c "print(f'{$BINARY_BYTES / (1024 * 1024):.3f}')")"
PACK_COUNT="$(find "$APP_BUNDLE/Contents/Resources/locales" -maxdepth 1 -name '*.json' ! -name 'manifest.json' | wc -l | tr -d ' ')"
echo "Native Mach-O binary size: ${BINARY_BYTES} bytes (${BINARY_MB} MB) — limit: 5.000 MB"
echo "Bundled locale JSON packs: ${PACK_COUNT} (+ manifest.json)"
if (( BINARY_BYTES >= MAX_BINARY_BYTES )); then
    echo "FAIL: Binary size ${BINARY_MB} MB exceeds 5 MB redline!" >&2
    exit 1
fi

echo ""
echo "=== [5/5] Static Quality Gates (0 Emoji, 0 Infinite Animations, <= 400 Lines) ==="
python3 - "$MACOS_DIR/Sources" "$MAX_SOURCE_LINES" <<'PY'
import re
import sys
from pathlib import Path

sources_dir = Path(sys.argv[1])
max_lines = int(sys.argv[2])

emoji_hits = []
infinite_hits = []
line_hits = []
swift_files = sorted(sources_dir.rglob("*.swift"))

INFINITE_RE = re.compile(r"\.repeatForever\b|repeatForever\s*\(")

for path in swift_files:
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()
    if len(lines) > max_lines:
        line_hits.append((str(path), len(lines)))

    for lineno, line in enumerate(lines, start=1):
        if INFINITE_RE.search(line):
            infinite_hits.append((str(path), lineno, line.strip()))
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
if emoji_hits:
    print(f"FAIL: Found {len(emoji_hits)} forbidden emoji codepoint(s):", file=sys.stderr)
    for hit in emoji_hits[:20]:
        print(f"  - {hit}", file=sys.stderr)
    errors = True

if infinite_hits:
    print(f"FAIL: Found {len(infinite_hits)} forbidden infinite animation(s):", file=sys.stderr)
    for hit in infinite_hits[:20]:
        print(f"  - {hit}", file=sys.stderr)
    errors = True

if line_hits:
    print(f"FAIL: Found {len(line_hits)} Swift file(s) exceeding {max_lines} lines:", file=sys.stderr)
    for path_str, count in line_hits:
        print(f"  - {path_str}: {count} lines", file=sys.stderr)
    errors = True

if errors:
    sys.exit(1)

print(
    f"PASS static scan ({len(swift_files)} Swift source files: "
    f"0 emoji, 0 infinite animations, all <= {max_lines} lines)"
)
PY

echo ""
echo "ALL MACOS VERIFICATION GATES PASSED."
