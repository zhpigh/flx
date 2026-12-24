#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# In-place installer for /Applications/flx.app that prevents macOS Launchpad "?"
# broken-inode icons by NEVER deleting /Applications/flx.app before syncing.
#
# Usage:
#   bash clients/macos/scripts/install-macos-app.sh [--source clients/macos/dist/flx.app] [--no-launch]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MACOS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
SRC_APP="$MACOS_DIR/dist/flx.app"
DST_APP="/Applications/flx.app"
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
LAUNCH_AFTER=1

while [[ $# -gt 0 ]]; do
    case "$1" in
        --source)
            SRC_APP="${2:-}"
            shift 2
            ;;
        --no-launch)
            LAUNCH_AFTER=0
            shift
            ;;
        *)
            echo "Unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

if [[ ! -d "$SRC_APP" || ! -x "$SRC_APP/Contents/MacOS/FlxMacApp" ]]; then
    echo "FAIL: Built flx.app not found at $SRC_APP" >&2
    exit 1
fi

# Clean up legacy uppercase /Applications/Flx.app ONLY when the exact on-disk basename is "Flx.app"
# (safe on case-insensitive APFS; never touches lowercase /Applications/flx.app).
if [ -d /Applications/Flx.app ] && [ "$(basename "$(realpath /Applications/Flx.app 2>/dev/null || echo)")" = "Flx.app" ]; then
    echo "Removing legacy uppercase /Applications/Flx.app..."
    rm -rf /Applications/Flx.app
fi

# Permanent in-place sync iron law: preserve target bundle inode so Launchpad never shows "?".
mkdir -p "$DST_APP"
rsync -a --delete "$SRC_APP/" "$DST_APP/"

# Re-register bundle metadata and icon immediately with LaunchServices.
"$LSREGISTER" -f "$DST_APP"

# Verify embedded Safari extension & full app signature strictly after sync.
codesign --verify --deep --strict --verbose=2 "$DST_APP"

if [[ "$LAUNCH_AFTER" -eq 1 ]]; then
    open -a "$DST_APP"
fi

echo "PASS: In-place installed and verified $DST_APP"
