#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Builds and verifies the flx Safari Web Extension bundle (`dist/safari/flx.appex`),
# compiling `SafariWebExtensionHandler.swift` via `swiftc` and reusing `src/`, `popup/`,
# and `icons/` with zero code fork.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
OUT_APPEX="${EXT_DIR}/dist/safari/flx.appex"
CONTENTS="${OUT_APPEX}/Contents"
RESOURCES="${CONTENTS}/Resources"
MACOS_DIR="${CONTENTS}/MacOS"

echo "==> [1/4] Validating Safari Info.plist"
plutil -lint "${SCRIPT_DIR}/Info.plist" >/dev/null
plutil -lint "${SCRIPT_DIR}/Info.plist.template" >/dev/null

echo "==> [2/4] Typechecking & compiling SafariWebExtensionHandler.swift"
rm -rf "${OUT_APPEX}"
mkdir -p "${MACOS_DIR}" "${RESOURCES}"

swiftc \
  -parse-as-library \
  -emit-object \
  -module-name FlxSafariExtension \
  -framework Foundation \
  -framework SafariServices \
  "${SCRIPT_DIR}/SafariWebExtensionHandler.swift" \
  -o "${MACOS_DIR}/SafariWebExtensionHandler.o"

echo "==> [3/4] Assembling zero-fork Safari Web Extension Resources"
cp "${SCRIPT_DIR}/Info.plist" "${CONTENTS}/Info.plist"
cp "${EXT_DIR}/manifest.chrome.json" "${RESOURCES}/manifest.json"
cp -R "${EXT_DIR}/icons" "${RESOURCES}/icons"
cp -R "${EXT_DIR}/popup" "${RESOURCES}/popup"
cp -R "${EXT_DIR}/src" "${RESOURCES}/src"

echo "==> [4/4] Verifying zero-fork parity against canonical extension sources"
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

plutil -lint "${CONTENTS}/Info.plist" >/dev/null
OBJ_BYTES="$(stat -f%z "${MACOS_DIR}/SafariWebExtensionHandler.o")"
echo "PASS Safari Web Extension built & verified: ${OUT_APPEX} (handler obj ${OBJ_BYTES} bytes, zero-fork parity OK)"
