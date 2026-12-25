#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Fast (~5s) incremental SwiftUI hot-reload helper for /Applications/flx.app.
# Skips Rust rebuild & full Fat-LTO; hot-swaps FlxMacApp Mach-O, ad-hoc signs, and relaunches ONLY /Applications/flx.app.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MACOS_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
APP_PATH="/Applications/flx.app"
CAPTURE_DIR=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --app) APP_PATH="${2:?missing --app path}"; shift 2 ;;
    --capture) CAPTURE_DIR="${2:?missing --capture dir}"; shift 2 ;;
    -h|--help)
      echo "Usage: $(basename "$0") [--app /Applications/flx.app] [--capture /tmp/flx-quick-snap]"
      exit 0
      ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [[ ! -d "${APP_PATH}/Contents/MacOS" ]]; then
  echo "ERROR: ${APP_PATH} not installed. Run build-and-verify-macos.sh + install-macos-app.sh once first." >&2
  exit 1
fi

echo "==> [1/3] Incremental swift build --product FlxMacApp"
(cd "${MACOS_DIR}" && swift build -j 2 --product FlxMacApp)
BIN_PATH="${MACOS_DIR}/.build/debug/FlxMacApp"
if [[ ! -x "${BIN_PATH}" ]]; then
  BIN_PATH="$(cd "${MACOS_DIR}" && swift build --show-bin-path)/FlxMacApp"
fi

echo "==> [2/3] Hot-swapping ${APP_PATH}/Contents/MacOS/FlxMacApp & ad-hoc codesign"
pkill -f "^${APP_PATH}/Contents/MacOS/FlxMacApp" || true
sleep 0.3
cp -f "${BIN_PATH}" "${APP_PATH}/Contents/MacOS/FlxMacApp"
chmod +x "${APP_PATH}/Contents/MacOS/FlxMacApp"
codesign --force --sign - "${APP_PATH}" >/dev/null 2>&1

echo "==> [3/3] Relaunching ${APP_PATH} in background (zero focus steal)"
open -g -a "${APP_PATH}"

if [[ -n "${CAPTURE_DIR}" ]]; then
  sleep 1.5
  mkdir -p "${CAPTURE_DIR}"
  WID="$("${ORCA_CLI_COMMAND:-orca}" computer get-app-state --app dev.flx.macos --no-screenshot --json 2>/dev/null | python3 -c 'import sys,json; print(json.load(sys.stdin)["result"]["snapshot"]["window"]["id"])' 2>/dev/null || true)"
  if [[ -n "${WID}" ]]; then
    OUT_PNG="${CAPTURE_DIR}/live-snap.png"
    screencapture -l "${WID}" -x -o "${OUT_PNG}"
    echo "Captured ${OUT_PNG} (WID=${WID})"
  else
    echo "WARN: Could not resolve flx window ID for live capture." >&2
  fi
fi

echo "PASS: Fast UI hot-reload complete for ${APP_PATH}."
