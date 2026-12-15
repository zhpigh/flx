#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Registers the flx Native Messaging Host (`com.flx.daemon`) for Chrome, Edge, Brave, and Firefox
# on macOS, pointing to `/Applications/Flx.app/Contents/Helpers/flxctl`.

set -euo pipefail

HOST_NAME="com.flx.daemon"
HOST_BIN="/Applications/Flx.app/Contents/Helpers/flxctl"
CHROME_EXT_ID="flxunpackedextensionidplaceholder"
FIREFOX_EXT_ID="flx@flx.dev"
DRY_RUN=0
UNINSTALL=0

usage() {
  cat <<EOF
Usage: $(basename "$0") [options]
  --host-path <path>       Path to flxctl helper (default: ${HOST_BIN})
  --chrome-ext-id <id>     Chrome/Edge/Brave extension ID (32-char lowercase ID)
  --firefox-ext-id <id>    Firefox gecko extension ID (default: ${FIREFOX_EXT_ID})
  --dry-run                Print target paths and JSON without writing files
  --uninstall              Remove installed Native Messaging manifests
  -h, --help               Show this help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --host-path) HOST_BIN="$2"; shift 2 ;;
    --chrome-ext-id) CHROME_EXT_ID="$2"; shift 2 ;;
    --firefox-ext-id) FIREFOX_EXT_ID="$2"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    --uninstall) UNINSTALL=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 1 ;;
  esac
done

CHROMIUM_DIRS=(
  "${HOME}/Library/Application Support/Google/Chrome/NativeMessagingHosts"
  "${HOME}/Library/Application Support/Microsoft Edge/NativeMessagingHosts"
  "${HOME}/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts"
)
FIREFOX_DIR="${HOME}/Library/Application Support/Mozilla/NativeMessagingHosts"

if [[ "${UNINSTALL}" -eq 1 ]]; then
  for dir in "${CHROMIUM_DIRS[@]}" "${FIREFOX_DIR}"; do
    target="${dir}/${HOST_NAME}.json"
    if [[ "${DRY_RUN}" -eq 1 ]]; then
      echo "[dry-run] rm -f \"${target}\""
    else
      rm -f "${target}"
      echo "Removed ${target}"
    fi
  done
  exit 0
fi

if [[ ! -x "${HOST_BIN}" ]]; then
  echo "WARN: Native host binary not found or not executable at ${HOST_BIN}" >&2
fi

CHROMIUM_JSON="$(cat <<EOF
{
  "name": "${HOST_NAME}",
  "description": "flx Local Control Plane Native Messaging Bridge (JSON-RPC 2.0 + Capability Token)",
  "path": "${HOST_BIN}",
  "type": "stdio",
  "allowed_origins": [
    "chrome-extension://${CHROME_EXT_ID}/"
  ]
}
EOF
)"

FIREFOX_JSON="$(cat <<EOF
{
  "name": "${HOST_NAME}",
  "description": "flx Local Control Plane Native Messaging Bridge (JSON-RPC 2.0 + Capability Token)",
  "path": "${HOST_BIN}",
  "type": "stdio",
  "allowed_extensions": [
    "${FIREFOX_EXT_ID}"
  ]
}
EOF
)"

write_manifest() {
  local dir="$1"
  local content="$2"
  local target="${dir}/${HOST_NAME}.json"
  if [[ "${DRY_RUN}" -eq 1 ]]; then
    echo "[dry-run] Would write ${target}"
    echo "${content}"
    return
  fi
  mkdir -p "${dir}"
  printf '%s\n' "${content}" > "${target}"
  chmod 0644 "${target}"
  echo "Installed ${target}"
}

for dir in "${CHROMIUM_DIRS[@]}"; do
  write_manifest "${dir}" "${CHROMIUM_JSON}"
done
write_manifest "${FIREFOX_DIR}" "${FIREFOX_JSON}"

echo "PASS Native Messaging host (${HOST_NAME}) configured -> ${HOST_BIN}"
