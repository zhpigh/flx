#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# RSI #25 Fast (<10s) macOS Performance & Integrity Ratchet:
# Verifies an existing flx.app bundle (dist or /Applications) for:
#   1. Bundle size <= 6.15 MiB (6,448,742 bytes; P0 sovereign.brain.v1 calibrated ratchet, well below 10 MB redline)
#   2. __swift5_fieldmd reflection metadata intact
#   3. Info.plist NSAppSleepDisabled = true (anti-App Nap)
#   4. Real cold-start median < 100 ms & observable_reactive=true (headless, 0 popups)
#   5. Host networksetup SHA-256 100% unchanged before vs after

set -euo pipefail

T_START="$(python3 -c 'import time; print(f"{time.perf_counter():.6f}")')"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_BUNDLE="${1:-}"

if [[ "$APP_BUNDLE" == "--app" ]]; then
    APP_BUNDLE="${2:-}"
fi

if [[ -z "$APP_BUNDLE" ]]; then
    if [[ -d "$REPO_ROOT/clients/macos/dist/flx.app" ]]; then
        APP_BUNDLE="$REPO_ROOT/clients/macos/dist/flx.app"
    elif [[ -d "/Applications/flx.app" ]]; then
        APP_BUNDLE="/Applications/flx.app"
    else
        echo "FAIL: No flx.app found at clients/macos/dist/flx.app or /Applications/flx.app (pass --app <path>)" >&2
        exit 1
    fi
fi

MAX_BUNDLE_BYTES=6448742  # 6.15 MiB = 6.15 * 1024 * 1024 (P0 sovereign.brain.v1 calibrated ratchet; well below 10 MB redline)
MAX_COLD_START_MS="100.0"

hash_networksetup() {
    networksetup -listallnetworkservices | tail -n +2 | while IFS= read -r s; do
        echo "=== $s ==="
        networksetup -getwebproxy "$s" 2>/dev/null || true
        networksetup -getsecurewebproxy "$s" 2>/dev/null || true
        networksetup -getsocksfirewallproxy "$s" 2>/dev/null || true
    done | shasum -a 256 | awk '{print $1}'
}

HASH_BEFORE="$(hash_networksetup)"

MACAPP_BIN="$APP_BUNDLE/Contents/MacOS/FlxMacApp"
PLIST="$APP_BUNDLE/Contents/Info.plist"
LOCALES_DIR="$APP_BUNDLE/Contents/Resources/locales"

[[ -x "$MACAPP_BIN" ]] || { echo "FAIL: Missing FlxMacApp binary at $MACAPP_BIN" >&2; exit 1; }
[[ -f "$PLIST" ]] || { echo "FAIL: Missing Info.plist at $PLIST" >&2; exit 1; }

# 1. Size <= 6.15 MiB
BUNDLE_BYTES="$(python3 - "$APP_BUNDLE" <<'PY'
import sys
from pathlib import Path
root = Path(sys.argv[1])
print(sum(p.stat().st_size for p in root.rglob("*") if p.is_file() and not p.is_symlink()))
PY
)"
BUNDLE_MIB="$(python3 -c "print(f'{int($BUNDLE_BYTES)/(1024*1024):.3f}')")"
if [[ "$BUNDLE_BYTES" -gt "$MAX_BUNDLE_BYTES" ]]; then
    echo "FAIL: flx.app size ${BUNDLE_MIB} MiB (${BUNDLE_BYTES} B) > 6.150 MiB limit" >&2
    exit 1
fi

# 1b. Lowercase flx.app bundle name & Info.plist CFBundleName/CFBundleDisplayName
APP_BASENAME="$(basename "$APP_BUNDLE")"
CF_NAME="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleName' "$PLIST" 2>/dev/null || echo "")"
CF_DISP="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleDisplayName' "$PLIST" 2>/dev/null || echo "")"
if [[ "$APP_BASENAME" != "flx.app" || "$CF_NAME" != "flx" || "$CF_DISP" != "flx" ]]; then
    echo "FAIL: Lowercase brand invariant violated (dir='$APP_BASENAME', CFBundleName='$CF_NAME', CFBundleDisplayName='$CF_DISP')" >&2
    exit 1
fi

# 2. __swift5_fieldmd intact & real codesign Identifier=dev.flx.macos
if ! otool -l "$MACAPP_BIN" | grep -F "sectname __swift5_fieldmd" >/dev/null; then
    echo "FAIL: Missing __swift5_fieldmd in $MACAPP_BIN" >&2
    exit 1
fi
CODESIGN_INFO="$(codesign -dvv "$APP_BUNDLE" 2>&1 || true)"
if ! printf '%s\n' "$CODESIGN_INFO" | grep -Fx "Identifier=dev.flx.macos" >/dev/null; then
    echo "FAIL: codesign -dvv missing exact Identifier=dev.flx.macos" >&2
    exit 1
fi

# 3. NSAppSleepDisabled = true (RSI #25 anti-App Nap)
APP_NAP_VAL="$(/usr/libexec/PlistBuddy -c 'Print :NSAppSleepDisabled' "$PLIST" 2>/dev/null || echo "missing")"
if [[ "$APP_NAP_VAL" != "true" ]]; then
    echo "FAIL: Info.plist NSAppSleepDisabled expected 'true', got '$APP_NAP_VAL'" >&2
    exit 1
fi

# 4. Headless cold-start (app_code < 100 ms, total < 500 ms) & observable_reactive=true (1 warmup + 3 measured runs)
BENCH_OUT="$(python3 - "$MACAPP_BIN" "$LOCALES_DIR" "$MAX_COLD_START_MS" <<'PY'
import json, os, statistics, subprocess, sys, time

bin_path, locales_dir, max_app_ms = sys.argv[1], sys.argv[2], float(sys.argv[3])
env = os.environ.copy()
if os.path.isdir(locales_dir):
    env["FLX_LOCALES_DIR"] = locales_dir

def run_once():
    t0 = time.perf_counter()
    p = subprocess.run([bin_path, "--bench-startup-json"], env=env, capture_output=True, text=True, timeout=5)
    wall = (time.perf_counter() - t0) * 1000.0
    if p.returncode != 0:
        raise RuntimeError(f"exit {p.returncode}: {p.stderr.strip()}")
    data = json.loads([ln for ln in p.stdout.splitlines() if ln.strip()][-1])
    if not data.get("ok") or not data.get("observable_reactive"):
        raise RuntimeError(f"benchmark invariant failed: {data}")
    ph = data.get("phases_ms", {})
    app_ms = sum(float(ph.get(k, 0.0)) for k in ("theme_ms", "locales_ms", "view_model_ms", "symbol_ms", "views_ms"))
    return wall, float(data["startup_ms"]), app_ms, int(data["rss_kb"])

_ = run_once()
walls, inits, apps, rsss = [], [], [], []
for _ in range(3):
    w, ini, app_ms, rss = run_once()
    walls.append(w); inits.append(ini); apps.append(app_ms); rsss.append(rss)

med_wall = statistics.median(walls)
med_init = statistics.median(inits)
med_app = statistics.median(apps)
med_rss_mb = statistics.median(rsss) / 1024.0
if med_app >= max_app_ms:
    print(f"FAIL: cold-start app_init median {med_app:.2f} ms >= {max_app_ms:.1f} ms", file=sys.stderr)
    sys.exit(1)
if med_wall >= 500.0:
    print(f"FAIL: cold-start wall median {med_wall:.2f} ms >= 500.0 ms", file=sys.stderr)
    sys.exit(1)
print(f"app_init={med_app:.2f}ms(<100ms) internal_init={med_init:.2f}ms wall={med_wall:.2f}ms rss={med_rss_mb:.2f}MB observable_reactive=true")
PY
)"

# 5. Host networksetup SHA-256 unchanged
HASH_AFTER="$(hash_networksetup)"
if [[ "$HASH_BEFORE" != "$HASH_AFTER" ]]; then
    echo "FAIL: host networksetup SHA-256 drifted ($HASH_BEFORE -> $HASH_AFTER)" >&2
    exit 1
fi

ELAPSED="$(python3 -c "import time; print(f'{time.perf_counter() - float($T_START):.2f}')")"
echo "PASS perf-ratchet (${ELAPSED}s): app=${APP_BUNDLE} size=${BUNDLE_MIB}MiB(<=6.15MiB) codesign_id=dev.flx.macos __swift5_fieldmd=ok NSAppSleepDisabled=true ${BENCH_OUT} networksetup_sha256=${HASH_AFTER}"
